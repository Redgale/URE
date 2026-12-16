use std::io::Read;
fn main(){ let mut s=String::new(); std::io::stdin().read_to_string(&mut s).unwrap(); println!("args={:?} stdin={:?} now_ok={}",std::env::args().collect::<Vec<_>>(),s,std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()>1_700_000_000); }
