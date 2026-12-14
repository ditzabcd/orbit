//! Deterministic subprocess fixture, compiled separately on each CI runner.
use std::{env,fs,io::{self,Write},process::exit};

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    if args[0] == "devices" {
        println!("List of devices attached\nDEMO\tdevice model:Pixel_8 transport_id:1");
        if env::var_os("MULTI").is_some() {println!("SECOND offline")}
        return;
    }
    assert_eq!(&args[..2], ["-s", "DEMO"]);
    let cmd = &args[4];
    let mode = env::var("MODE").unwrap_or_default();
    if cmd.starts_with("cd ") {
        print!("d\0Camera\0d\0Music\0d\0Voice\016384\0meeting notes.txt\02516582\0photo.jpg\0");
    } else if cmd.contains("stat -c") {
        println!("{}",if mode=="large" {1<<30} else {3});
    } else if cmd.starts_with("cat >") {
        io::copy(&mut io::stdin(),&mut fs::File::create("upload").unwrap()).unwrap();
        if mode=="full" {eprintln!("No space left on device");exit(1)}
    } else if cmd.starts_with("cat ") {
        match mode.as_str(){
            "denied"=>{eprintln!("Permission denied");exit(1)},
            "offline"=>{eprintln!("device offline");exit(1)},
            "partial"=>print!("a"),
            "slow"=>std::thread::sleep(std::time::Duration::from_secs(30)),
            "large"=>{let buf=vec![42;1048576];let mut out=io::stdout().lock();for _ in 0..1024{out.write_all(&buf).unwrap();}},
            _=>print!("abc")
        }
    } else if cmd.starts_with("sha256sum") {
        if mode=="mismatch"{println!("wrong")}else{println!("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  file")}
    } else if cmd.contains("mv -") {fs::rename("upload","final").unwrap();}
    else if cmd.starts_with("rm -f"){let _=fs::remove_file("upload");}
    else if cmd.contains("getprop") {print!("Pixel 8\014\034\0");}
    else if cmd.contains("dumpsys battery") {print!("status: 3\nlevel: 0\nscale: 100\ntemperature: 275\0\0\0");}
    else if !cmd.contains("set -C"){panic!("Unexpected ADB operation {cmd}")}
}
