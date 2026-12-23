use ai_native_protocol::{Profile, LIMIT};
use std::io::{self, Read};
fn run() -> Result<String, &'static str> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.as_slice() == ["--version"] {
        println!("ai-native-protocol {}", env!("CARGO_PKG_VERSION"));
        return Ok(String::new());
    }
    let profile = Profile::aap()?;
    if args.as_slice() == ["describe"] {
        return Ok(profile.describe().to_string());
    }
    let mut input = String::new();
    io::stdin()
        .take((LIMIT + 1) as u64)
        .read_to_string(&mut input)
        .map_err(|_| "invalid_input")?;
    if input.len() > LIMIT {
        return Err("record_too_large");
    }
    match args.as_slice() {
        [mode] if mode=="inspect-run"=>ai_native_protocol::live::inspect(&input).map(|s|s.to_string()),
        [mode] if mode=="negotiate"=>Ok(profile.select_peer(&input)?.to_string()),
        [mode,path] if mode=="pack-for"=>{
            let mut document=String::new();
            std::fs::File::open(path).map_err(|_|"peer_unavailable")?.take((LIMIT+1) as u64)
                .read_to_string(&mut document).map_err(|_|"invalid_peer")?;
            profile.pack_for(&document,&input)
        }
        [mode, list] if mode == "pack" => {
            profile.pack(&list.split(',').collect::<Vec<_>>(), &input)
        }
        [mode, name] if mode == "unpack" => profile.unpack(name, &input),
        [mode, source, targets] if mode == "bridge" => {
            let payload=profile.unpack(source,&input)?;
            profile.pack(&targets.split(',').collect::<Vec<_>>(), &payload)
        }
        _ => Err("usage: ai-native-protocol describe | negotiate | pack-for FILE | pack BINDING[,BINDING...] | unpack BINDING | bridge SOURCE TARGETS"),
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
