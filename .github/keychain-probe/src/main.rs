fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    println!("build {}", option_env!("PROBE_BUILD").unwrap_or("none"));
    for account in &args[1..] {
        let entry = keyring::Entry::new("dotori-probe", account).unwrap();
        match args[0].as_str() {
            "write" => println!("{account}: {:?}", entry.set_secret(&[7u8; 32])),
            _ => println!("{account}: {:?}", entry.get_secret().map(|b| b.len())),
        }
    }
}
