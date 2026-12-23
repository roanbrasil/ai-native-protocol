use ai_native_protocol::{Profile, LIMIT};
use std::io::{self, Read};
fn run() -> Result<String, &'static str> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.as_slice() == ["--version"] {
        println!("ai-native-protocol {}", env!("CARGO_PKG_VERSION"));
        return Ok(String::new());
    }
    let mut input = String::new();
    io::stdin()
        .take((LIMIT + 1) as u64)
        .read_to_string(&mut input)
        .map_err(|_| "invalid_input")?;
    if input.len() > LIMIT {
        return Err("record_too_large");
    }
    let profile = Profile::aap()?;
    match args.as_slice() {
        [mode, list] if mode == "pack" => {
            profile.pack(&list.split(',').collect::<Vec<_>>(), &input)
        }
        [mode, name] if mode == "unpack" => profile.unpack(name, &input),
        [mode, source, targets] if mode == "bridge" => {
            let payload=profile.unpack(source,&input)?;
            profile.pack(&targets.split(',').collect::<Vec<_>>(), &payload)
        }
        _ => Err("usage: ai-native-protocol pack BINDING[,BINDING...] | unpack BINDING | bridge SOURCE TARGETS"),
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
