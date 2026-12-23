use ai_native_protocol::{Profile, LIMIT};
use std::io::{self, BufRead, Read, Write};
fn peer(path: &str) -> Result<String, &'static str> {
    let mut document = String::new();
    std::fs::File::open(path)
        .map_err(|_| "peer_unavailable")?
        .take((LIMIT + 1) as u64)
        .read_to_string(&mut document)
        .map_err(|_| "invalid_peer")?;
    Ok(document)
}

fn pipe(profile: &Profile, path: &str) -> Result<String, &'static str> {
    let session = profile.session(&peer(path)?)?;
    let mut reader = io::stdin().lock();
    let mut writer = io::stdout().lock();
    let mut line = String::new();
    loop {
        line.clear();
        let count = reader
            .by_ref()
            .take((session.max_bytes() + 2) as u64)
            .read_line(&mut line)
            .map_err(|_| "invalid_input")?;
        if count == 0 {
            break;
        }
        let record = line.strip_suffix('\n').unwrap_or(&line);
        let record = record.strip_suffix('\r').unwrap_or(record);
        let wire = session.pack(record)?;
        writeln!(writer, "{wire}")
            .and_then(|_| writer.flush())
            .map_err(|_| "output_failed")?;
    }
    Ok(String::new())
}

fn run() -> Result<String, &'static str> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|v| v == "binary") {
        return binary(&args[1..]);
    }
    if args.as_slice() == ["--version"] {
        println!("ai-native-protocol {}", env!("CARGO_PKG_VERSION"));
        return Ok(String::new());
    }
    if args.as_slice() == ["catalog"] {
        return Ok(Profile::catalog()?.to_string());
    }
    let (profile, args) = match args.as_slice() {
        [flag, name, rest @ ..] if flag == "--profile" => (Profile::named(name)?, rest),
        rest => (Profile::aap()?, rest),
    };
    if args == ["describe"] {
        return Ok(profile.describe().to_string());
    }
    if let [mode, path] = args {
        if mode == "pipe" {
            return pipe(&profile, path);
        }
    }
    let mut input = String::new();
    io::stdin()
        .take((LIMIT + 1) as u64)
        .read_to_string(&mut input)
        .map_err(|_| "invalid_input")?;
    if input.len() > LIMIT {
        return Err("record_too_large");
    }
    match args {
        [mode] if mode=="inspect-run"=>ai_native_protocol::live::inspect(&input).map(|s|s.to_string()),
        [mode] if mode=="negotiate"=>Ok(profile.select_peer(&input)?.to_string()),
        [mode,path] if mode=="pack-for"=>profile.pack_for(&peer(path)?,&input),
        [mode, list] if mode == "pack" => {
            profile.pack(&list.split(',').collect::<Vec<_>>(), &input)
        }
        [mode, name] if mode == "unpack" => profile.unpack(name, &input),
        [mode, source, targets] if mode == "bridge" => {
            let payload=profile.unpack(source,&input)?;
            profile.pack(&targets.split(',').collect::<Vec<_>>(), &payload)
        }
        _ => Err("usage: ai-native-protocol [--profile decision|live|offer] describe | catalog | inspect-run | negotiate | pack-for FILE | pipe FILE | pack BINDING[,BINDING...] | unpack BINDING | bridge SOURCE TARGETS"),
    }
}
fn main() {
    match run() {
        Ok(output) => print!("{output}"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1)
        }
    }
}

fn binary(args: &[String]) -> Result<String, &'static str> {
    use ai_native_protocol::{binary::Registry, PROFILES};
    let [op, name, policy, rest @ ..] = args else {
        return Err("usage: binary hello|pack|unpack PROFILE plain|zlib [PEER_FILE CHANNEL]");
    };
    let registry = Registry::standard()?;
    let code = PROFILES
        .iter()
        .position(|s| s == name)
        .ok_or("unsupported_profile")? as u8
        + 1;
    #[cfg(feature = "compact")]
    if matches!(policy.as_str(), "auto" | "packed" | "json2") {
        use ai_native_protocol::binary::compact::Policy;
        let formats = match policy.as_str() {
            "auto" => Policy::AUTO,
            "packed" => Policy::PACKED,
            _ => Policy::default(),
        };
        if op == "hello" && rest.is_empty() {
            return registry.propose(code, formats);
        }
        let [path, id] = rest else {
            return Err("missing_peer_or_channel");
        };
        let channel = id.parse().map_err(|_| "invalid_channel")?;
        let session = registry.compact(code, formats, &peer(path)?)?;
        return transform(
            op,
            channel,
            |id, data| session.encode(id, data),
            |id, frame| session.decode(id, frame),
        );
    }
    let compress = match policy.as_str() {
        "plain" => false,
        "zlib" => true,
        _ => return Err("unsupported_compression"),
    };
    if op == "hello" && rest.is_empty() {
        return registry.advertise(code, compress);
    }
    let [path, id] = rest else {
        return Err("missing_peer_or_channel");
    };
    let channel = id.parse().map_err(|_| "invalid_channel")?;
    let session = registry.negotiate(code, compress, &peer(path)?)?;
    transform(
        op,
        channel,
        |id, data| session.encode(id, data),
        |id, frame| session.decode(id, frame),
    )
}

fn transform(
    op: &str,
    channel: u32,
    encode: impl for<'a> Fn(
        u32,
        &'a str,
    ) -> ai_native_protocol::Result<ai_native_protocol::binary::Frame<'a>>,
    decode: impl for<'a> Fn(u32, &'a [u8]) -> ai_native_protocol::Result<std::borrow::Cow<'a, str>>,
) -> Result<String, &'static str> {
    let mut data = Vec::new();
    io::stdin()
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|_| "invalid_input")?;
    match op {
        "pack" => {
            let frame = encode(
                channel,
                std::str::from_utf8(&data).map_err(|_| "invalid_utf8")?,
            )?;
            let mut out = io::stdout().lock();
            out.write_all(&frame.header)
                .and_then(|_| out.write_all(&frame.body))
                .and_then(|_| out.flush())
                .map_err(|_| "output_failed")?;
            Ok(String::new())
        }
        "unpack" => Ok(decode(channel, &data)?.into_owned()),
        _ => Err("invalid_binary_command"),
    }
}
