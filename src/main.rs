//! PC Transfer: send files and folders from one PC to another over a LAN cable,
//! Wi-Fi or a mobile hotspot. No internet needed. The receiver is found
//! automatically on the local network (UDP broadcast).
//!
//! Usage:
//!   pc-transfer                       interactive menu (double-click friendly)
//!   pc-transfer receive [-d DIR] [-p PORT]
//!   pc-transfer send [--to IP[:PORT]] <file-or-folder>...
//!   pc-transfer <file-or-folder>...   same as send (drag & drop onto the .exe)

use std::collections::HashSet;
use std::env;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Component, Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

const DEFAULT_PORT: u16 = 47800;
const DISCOVERY_PORT: u16 = 47801;
const MAGIC: &[u8; 4] = b"PCTX";
const VERSION: u8 = 1;
const PROBE: &[u8] = b"PCTX?";
const REPLY: &[u8] = b"PCTX!";
const BUF_SIZE: usize = 1 << 20;

const TAG_END: u8 = 0;
const TAG_FILE: u8 = 1;
const TAG_DIR: u8 = 2;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let interactive = args.is_empty();
    let result = if interactive { menu() } else { run_cli(&args) };
    if let Err(e) = result {
        eprintln!("\nError: {e}");
        if interactive {
            pause();
        }
        std::process::exit(1);
    }
    if interactive {
        pause();
    }
}

fn run_cli(args: &[String]) -> Res<()> {
    match args[0].as_str() {
        "-h" | "--help" | "help" => {
            print_help();
            Ok(())
        }
        "receive" | "recv" | "r" => {
            let mut dir = default_receive_dir();
            let mut port = DEFAULT_PORT;
            let mut it = args[1..].iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "-d" | "--dir" => dir = PathBuf::from(it.next().ok_or("--dir needs a value")?),
                    "-p" | "--port" => port = it.next().ok_or("--port needs a value")?.parse()?,
                    other => return Err(format!("unknown option: {other}").into()),
                }
            }
            receive(&dir, port, false)
        }
        "send" | "s" => {
            let mut to = None;
            let mut paths = Vec::new();
            let mut it = args[1..].iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "-t" | "--to" => to = Some(it.next().ok_or("--to needs a value")?.clone()),
                    _ => paths.push(PathBuf::from(a)),
                }
            }
            send(&paths, to.as_deref())
        }
        // Files dragged onto the .exe arrive as plain arguments.
        _ if args.iter().all(|a| Path::new(a).exists()) => {
            let paths: Vec<PathBuf> = args.iter().map(PathBuf::from).collect();
            let r = send(&paths, None);
            pause();
            r
        }
        other => {
            print_help();
            Err(format!("unknown command: {other}").into())
        }
    }
}

fn print_help() {
    println!(
        "PC Transfer {ver} - LAN cable / Wi-Fi se PC-to-PC file transfer

Usage:
  pc-transfer                         menu (double-click)
  pc-transfer receive [-d DIR] [-p PORT]
  pc-transfer send [--to IP] <file/folder>...

Receiver PC pe pehle 'receive' chalao, phir sender PC pe 'send'.
Default receive folder: {dir}",
        ver = env!("CARGO_PKG_VERSION"),
        dir = default_receive_dir().display()
    );
}

// ---------------------------------------------------------------- menu

fn menu() -> Res<()> {
    println!("==============================================");
    println!("  PC Transfer {}  (LAN cable / Wi-Fi)", env!("CARGO_PKG_VERSION"));
    println!("==============================================");
    println!("  1) Receive  - is PC pe files lo");
    println!("  2) Send     - is PC se files bhejo");
    println!("  3) Help");
    match prompt("\nChoose 1/2/3: ")?.as_str() {
        "1" => {
            let def = default_receive_dir();
            let d = prompt(&format!("Save folder [Enter = {}]: ", def.display()))?;
            let dir = if d.is_empty() { def } else { PathBuf::from(clean_path(&d)) };
            receive(&dir, DEFAULT_PORT, false)
        }
        "2" => {
            println!("File/folder ka path likho ya window me drag & drop karo.");
            println!("Har line me ek path. Khaali Enter = done.");
            let mut paths = Vec::new();
            loop {
                let line = prompt("> ")?;
                if line.is_empty() {
                    break;
                }
                let p = PathBuf::from(clean_path(&line));
                if p.exists() {
                    paths.push(p);
                } else {
                    println!("  Nahi mila: {}", p.display());
                }
            }
            let to = prompt("Receiver ka IP [Enter = auto-search]: ")?;
            send(&paths, if to.is_empty() { None } else { Some(&to) })
        }
        _ => {
            print_help();
            Ok(())
        }
    }
}

fn prompt(msg: &str) -> Res<String> {
    print!("{msg}");
    io::stdout().flush()?;
    let mut s = String::new();
    io::stdin().lock().read_line(&mut s)?;
    Ok(s.trim().to_string())
}

/// Drag & drop into a console pastes paths wrapped in quotes (Windows) or
/// with escaped spaces (Linux/macOS terminals).
fn clean_path(s: &str) -> String {
    let s = s.trim();
    let s = s.trim_matches(|c| c == '"' || c == '\'');
    if cfg!(windows) { s.to_string() } else { s.replace("\\ ", " ") }
}

fn pause() {
    print!("\nEnter dabao band karne ke liye...");
    let _ = io::stdout().flush();
    let _ = io::stdin().lock().read_line(&mut String::new());
}

fn default_receive_dir() -> PathBuf {
    let home = env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("Downloads").join("PC-Transfer")
}

fn hostname() -> String {
    env::var("COMPUTERNAME")
        .or_else(|_| env::var("HOSTNAME"))
        .ok()
        .or_else(|| fs::read_to_string("/etc/hostname").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "PC".into())
}

/// Non-loopback IPv4 addresses with their broadcast address.
fn local_ipv4() -> Vec<(String, Ipv4Addr, Option<Ipv4Addr>)> {
    let mut out = Vec::new();
    if let Ok(ifs) = if_addrs::get_if_addrs() {
        for i in ifs {
            if let if_addrs::IfAddr::V4(v4) = &i.addr {
                if !v4.ip.is_loopback() {
                    out.push((i.name.clone(), v4.ip, v4.broadcast));
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- receive

fn receive(dir: &Path, port: u16, once: bool) -> Res<()> {
    fs::create_dir_all(dir)?;
    let listener = TcpListener::bind(("0.0.0.0", port))
        .map_err(|e| format!("port {port} open nahi hua ({e}). Kya program pehle se chal raha hai?"))?;
    let port = listener.local_addr()?.port();
    thread::spawn(move || discovery_responder(port));

    println!("\nReceiver ready. Files yahan save hongi: {}", dir.display());
    println!("Is PC ke IP addresses (sender pe auto-search fail ho to inme se ek daalo):");
    for (name, ip, _) in local_ipv4() {
        println!("   {ip:<16} ({name})");
    }
    println!("Port: {port}");
    println!("Windows Firewall puche to 'Allow access' dabao.");
    println!("Waiting... (band karne ke liye Ctrl+C)\n");

    for stream in listener.incoming() {
        let stream = match stream {
            Ok(s) => s,
            Err(e) => {
                eprintln!("connection error: {e}");
                continue;
            }
        };
        let peer = stream.peer_addr().map(|a| a.to_string()).unwrap_or_default();
        println!("Connected: {peer}");
        match handle_incoming(stream, dir) {
            Ok((files, bytes, secs)) => println!(
                "\nDone: {files} file(s), {} in {secs:.1}s ({}/s)\n",
                human(bytes),
                human((bytes as f64 / secs.max(0.001)) as u64)
            ),
            Err(e) => eprintln!("\nTransfer failed: {e}\n"),
        }
        if once {
            break;
        }
        println!("Waiting for next transfer...");
    }
    Ok(())
}

fn discovery_responder(tcp_port: u16) {
    let sock = match UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("(auto-search band hai: UDP {DISCOVERY_PORT} bind nahi hua: {e}. IP manually do.)");
            return;
        }
    };
    let name = hostname();
    let mut buf = [0u8; 64];
    loop {
        if let Ok((n, from)) = sock.recv_from(&mut buf) {
            if &buf[..n] == PROBE {
                let mut msg = REPLY.to_vec();
                msg.extend_from_slice(&tcp_port.to_be_bytes());
                msg.extend_from_slice(name.as_bytes());
                let _ = sock.send_to(&msg, from);
            }
        }
    }
}

fn handle_incoming(stream: TcpStream, dir: &Path) -> Res<(u64, u64, f64)> {
    stream.set_nodelay(true).ok();
    let mut w = stream.try_clone()?;
    let mut r = BufReader::with_capacity(BUF_SIZE, stream);

    let mut magic = [0u8; 5];
    r.read_exact(&mut magic)?;
    if &magic[..4] != MAGIC {
        return Err("ye PC Transfer client nahi hai".into());
    }
    if magic[4] != VERSION {
        return Err(format!("version mismatch (dono PC pe same version chalao): {}", magic[4]).into());
    }
    let total = read_u64(&mut r)?;
    let count = read_u64(&mut r)?;
    println!("Incoming: {count} file(s), {}", human(total));

    let start = Instant::now();
    let mut done: u64 = 0;
    let mut files: u64 = 0;
    let mut buf = vec![0u8; BUF_SIZE];
    let mut progress = Progress::new(total);
    loop {
        let mut tag = [0u8; 1];
        r.read_exact(&mut tag)?;
        match tag[0] {
            TAG_END => break,
            TAG_DIR => {
                let rel = read_string(&mut r)?;
                fs::create_dir_all(dir.join(safe_relative(&rel)?))?;
            }
            TAG_FILE => {
                let rel = read_string(&mut r)?;
                let size = read_u64(&mut r)?;
                let target = unique_path(dir.join(safe_relative(&rel)?));
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                let part = target.with_file_name(format!(
                    "{}.part",
                    target.file_name().unwrap().to_string_lossy()
                ));
                let mut out = BufWriter::with_capacity(BUF_SIZE, File::create(&part)?);
                let mut left = size;
                while left > 0 {
                    let n = r.read(&mut buf[..left.min(BUF_SIZE as u64) as usize])?;
                    if n == 0 {
                        drop(out);
                        let _ = fs::remove_file(&part);
                        return Err("connection beech me toot gaya".into());
                    }
                    out.write_all(&buf[..n])?;
                    left -= n as u64;
                    done += n as u64;
                    progress.update(done, &rel);
                }
                out.flush()?;
                drop(out);
                fs::rename(&part, &target)?;
                files += 1;
            }
            t => return Err(format!("protocol error (tag {t})").into()),
        }
    }
    progress.finish(done);
    w.write_all(b"DONE")?;
    w.write_all(&done.to_be_bytes())?;
    w.flush()?;
    Ok((files, done, start.elapsed().as_secs_f64()))
}

/// Turn a '/'-separated path from the network into a safe relative path:
/// no absolute paths, drive letters or `..` that could escape the target folder.
fn safe_relative(rel: &str) -> Res<PathBuf> {
    let mut out = PathBuf::new();
    for part in rel.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        let bad = part == ".."
            || part.contains(['\\', ':', '\0'])
            || Path::new(part).components().any(|c| !matches!(c, Component::Normal(_)));
        if bad {
            return Err(format!("unsafe path rejected: {rel}").into());
        }
        out.push(part);
    }
    if out.as_os_str().is_empty() {
        return Err("empty path".into());
    }
    Ok(out)
}

/// `photo.jpg` -> `photo (1).jpg` if it already exists.
fn unique_path(p: PathBuf) -> PathBuf {
    if !p.exists() {
        return p;
    }
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for i in 1.. {
        let c = p.with_file_name(format!("{stem} ({i}){ext}"));
        if !c.exists() {
            return c;
        }
    }
    unreachable!()
}

// ---------------------------------------------------------------- send

struct Entry {
    src: PathBuf,
    rel: String,
    size: u64,
    is_dir: bool,
}

fn collect(paths: &[PathBuf]) -> Res<Vec<Entry>> {
    let mut out = Vec::new();
    for p in paths {
        let meta = fs::metadata(p).map_err(|e| format!("{}: {e}", p.display()))?;
        let name = p
            .canonicalize()?
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| format!("{}: naam nahi mila", p.display()))?;
        if meta.is_dir() {
            walk(p, &name, &mut out)?;
        } else {
            out.push(Entry { src: p.clone(), rel: name, size: meta.len(), is_dir: false });
        }
    }
    Ok(out)
}

fn walk(dir: &Path, rel: &str, out: &mut Vec<Entry>) -> Res<()> {
    out.push(Entry { src: dir.to_path_buf(), rel: rel.to_string(), size: 0, is_dir: true });
    let mut items: Vec<_> = fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
    items.sort_by_key(|e| e.file_name());
    for e in items {
        let path = e.path();
        let child = format!("{rel}/{}", e.file_name().to_string_lossy());
        let meta = match fs::metadata(&path) {
            Ok(m) => m,
            Err(err) => {
                eprintln!("skip {}: {err}", path.display());
                continue;
            }
        };
        if meta.is_dir() {
            walk(&path, &child, out)?;
        } else if meta.is_file() {
            out.push(Entry { src: path, rel: child, size: meta.len(), is_dir: false });
        }
    }
    Ok(())
}

fn send(paths: &[PathBuf], to: Option<&str>) -> Res<()> {
    if paths.is_empty() {
        return Err("koi file/folder nahi diya".into());
    }
    let entries = collect(paths)?;
    let files: Vec<&Entry> = entries.iter().filter(|e| !e.is_dir).collect();
    let total: u64 = files.iter().map(|e| e.size).sum();
    println!("Bhejna hai: {} file(s), {}", files.len(), human(total));

    let addr = match to {
        Some(t) => parse_addr(t)?,
        None => pick_receiver()?,
    };
    println!("Connecting to {addr} ...");
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(10)).map_err(|e| {
        format!("{addr} se connect nahi hua ({e}). Receiver chal raha hai? Firewall allow kiya?")
    })?;
    stream.set_nodelay(true).ok();
    let mut resp = stream.try_clone()?;
    let mut w = BufWriter::with_capacity(BUF_SIZE, stream);

    w.write_all(MAGIC)?;
    w.write_all(&[VERSION])?;
    w.write_all(&total.to_be_bytes())?;
    w.write_all(&(files.len() as u64).to_be_bytes())?;

    let start = Instant::now();
    let mut done: u64 = 0;
    let mut buf = vec![0u8; BUF_SIZE];
    let mut progress = Progress::new(total);
    for e in &entries {
        if e.is_dir {
            w.write_all(&[TAG_DIR])?;
            write_string(&mut w, &e.rel)?;
            continue;
        }
        let mut f = File::open(&e.src).map_err(|err| format!("{}: {err}", e.src.display()))?;
        w.write_all(&[TAG_FILE])?;
        write_string(&mut w, &e.rel)?;
        w.write_all(&e.size.to_be_bytes())?;
        // Send exactly the announced size, even if the file changes meanwhile.
        let mut left = e.size;
        while left > 0 {
            let want = left.min(BUF_SIZE as u64) as usize;
            let n = f.read(&mut buf[..want])?;
            if n == 0 {
                // File shrank: pad with zeros so the stream stays in sync.
                buf[..want].fill(0);
                w.write_all(&buf[..want])?;
                left -= want as u64;
                done += want as u64;
                eprintln!("\nwarning: {} padh te waqt chhoti ho gayi", e.rel);
                continue;
            }
            w.write_all(&buf[..n])?;
            left -= n as u64;
            done += n as u64;
            progress.update(done, &e.rel);
        }
    }
    w.write_all(&[TAG_END])?;
    w.flush()?;
    progress.finish(done);

    let mut ack = [0u8; 12];
    resp.read_exact(&mut ack)
        .map_err(|e| format!("receiver ne confirm nahi kiya: {e}"))?;
    let got = u64::from_be_bytes(ack[4..12].try_into().unwrap());
    if &ack[..4] != b"DONE" || got != total {
        return Err(format!("receiver ko {got} bytes mile, bheje {total}").into());
    }
    let secs = start.elapsed().as_secs_f64();
    println!(
        "\nSuccess! {} file(s), {} in {secs:.1}s ({}/s)",
        files.len(),
        human(total),
        human((total as f64 / secs.max(0.001)) as u64)
    );
    Ok(())
}

fn parse_addr(s: &str) -> Res<SocketAddr> {
    if let Ok(a) = s.parse::<SocketAddr>() {
        return Ok(a);
    }
    let ip: IpAddr = s.parse().map_err(|_| format!("galat IP: {s}"))?;
    Ok(SocketAddr::new(ip, DEFAULT_PORT))
}

/// Broadcast a probe on every interface and collect replies for ~2 seconds.
fn discover() -> Res<Vec<(SocketAddr, String)>> {
    let sock = UdpSocket::bind(("0.0.0.0", 0))?;
    sock.set_broadcast(true)?;
    sock.set_read_timeout(Some(Duration::from_millis(300)))?;

    let mut targets: Vec<Ipv4Addr> = vec![Ipv4Addr::BROADCAST];
    for (_, _, bcast) in local_ipv4() {
        if let Some(b) = bcast {
            targets.push(b);
        }
    }
    let own: HashSet<IpAddr> = local_ipv4().into_iter().map(|(_, ip, _)| IpAddr::V4(ip)).collect();

    let mut found: Vec<(SocketAddr, String)> = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut buf = [0u8; 512];
    let mut round = 0;
    while Instant::now() < deadline {
        if round % 3 == 0 {
            for t in &targets {
                let _ = sock.send_to(PROBE, (*t, DISCOVERY_PORT));
            }
        }
        round += 1;
        while let Ok((n, from)) = sock.recv_from(&mut buf) {
            if n >= REPLY.len() + 2 && &buf[..REPLY.len()] == REPLY {
                let port = u16::from_be_bytes([buf[REPLY.len()], buf[REPLY.len() + 1]]);
                let name = String::from_utf8_lossy(&buf[REPLY.len() + 2..n]).into_owned();
                let addr = SocketAddr::new(from.ip(), port);
                if !found.iter().any(|(a, _)| *a == addr) {
                    found.push((addr, name));
                }
            }
        }
    }
    // Prefer other machines; keep our own only if nothing else answered (testing).
    if found.iter().any(|(a, _)| !own.contains(&a.ip())) {
        found.retain(|(a, _)| !own.contains(&a.ip()));
    }
    Ok(found)
}

fn pick_receiver() -> Res<SocketAddr> {
    println!("Receiver dhoondh rahe hain...");
    let found = discover()?;
    match found.len() {
        0 => Err("koi receiver nahi mila. Doosre PC pe 'Receive' chalao, ya --to <IP> se IP do.".into()),
        1 => {
            println!("Mila: {} ({})", found[0].1, found[0].0);
            Ok(found[0].0)
        }
        _ => {
            for (i, (a, n)) in found.iter().enumerate() {
                println!("  {}) {n} ({a})", i + 1);
            }
            let c: usize = prompt("Kis PC ko bhejna hai? ")?.parse().map_err(|_| "galat choice")?;
            found.get(c.wrapping_sub(1)).map(|f| f.0).ok_or_else(|| "galat choice".into())
        }
    }
}

// ---------------------------------------------------------------- helpers

fn write_string(w: &mut impl Write, s: &str) -> io::Result<()> {
    w.write_all(&(s.len() as u32).to_be_bytes())?;
    w.write_all(s.as_bytes())
}

fn read_string(r: &mut impl Read) -> Res<String> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > 64 * 1024 {
        return Err("path too long".into());
    }
    let mut b = vec![0u8; len];
    r.read_exact(&mut b)?;
    Ok(String::from_utf8(b)?)
}

fn read_u64(r: &mut impl Read) -> io::Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_be_bytes(b))
}

fn human(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{b} B") } else { format!("{v:.1} {}", U[i]) }
}

struct Progress {
    total: u64,
    start: Instant,
    last: Instant,
}

impl Progress {
    fn new(total: u64) -> Self {
        let now = Instant::now();
        Progress { total, start: now, last: now - Duration::from_secs(1) }
    }

    fn update(&mut self, done: u64, name: &str) {
        if self.last.elapsed() < Duration::from_millis(200) {
            return;
        }
        self.last = Instant::now();
        let pct = if self.total == 0 { 100.0 } else { done as f64 * 100.0 / self.total as f64 };
        let speed = done as f64 / self.start.elapsed().as_secs_f64().max(0.001);
        let short: String = if name.chars().count() > 30 {
            let tail: String = name.chars().rev().take(29).collect::<Vec<_>>().into_iter().rev().collect();
            format!("…{tail}")
        } else {
            name.to_string()
        };
        print!(
            "\r{pct:5.1}%  {} / {}  {}/s  {short:<30}",
            human(done),
            human(self.total),
            human(speed as u64)
        );
        let _ = io::stdout().flush();
    }

    fn finish(&mut self, done: u64) {
        self.last = Instant::now() - Duration::from_secs(1);
        self.update(done, "");
        println!();
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsafe_paths() {
        assert!(safe_relative("../etc/passwd").is_err());
        assert!(safe_relative("a/../../b").is_err());
        assert!(safe_relative("C:/Windows").is_err());
        assert!(safe_relative("a\\..\\b").is_err());
        assert_eq!(safe_relative("/abs/x.txt").unwrap(), PathBuf::from("abs/x.txt"));
        assert_eq!(safe_relative("dir/sub/f.bin").unwrap(), PathBuf::from("dir/sub/f.bin"));
    }

    #[test]
    fn end_to_end_transfer() {
        let base = env::temp_dir().join(format!("pctx-test-{}", std::process::id()));
        let src = base.join("src");
        let dst = base.join("dst");
        fs::create_dir_all(src.join("folder/sub")).unwrap();
        fs::create_dir_all(src.join("folder/empty")).unwrap();
        let big: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        fs::write(src.join("folder/sub/big.bin"), &big).unwrap();
        fs::write(src.join("folder/a.txt"), b"hello").unwrap();
        fs::write(src.join("single.txt"), b"").unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let dst2 = dst.clone();
        fs::create_dir_all(&dst).unwrap();
        let h = thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            handle_incoming(s, &dst2).unwrap()
        });
        send(
            &[src.join("folder"), src.join("single.txt")],
            Some(&format!("127.0.0.1:{port}")),
        )
        .unwrap();
        let (files, bytes, _) = h.join().unwrap();
        assert_eq!(files, 3);
        assert_eq!(bytes, big.len() as u64 + 5);
        assert_eq!(fs::read(dst.join("folder/sub/big.bin")).unwrap(), big);
        assert_eq!(fs::read(dst.join("folder/a.txt")).unwrap(), b"hello");
        assert!(dst.join("folder/empty").is_dir());
        assert!(dst.join("single.txt").exists());
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn unique_names() {
        let base = env::temp_dir().join(format!("pctx-uniq-{}", std::process::id()));
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join("p.jpg"), b"x").unwrap();
        assert_eq!(unique_path(base.join("p.jpg")), base.join("p (1).jpg"));
        fs::remove_dir_all(&base).unwrap();
    }
}
