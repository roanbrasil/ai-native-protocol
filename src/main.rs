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
