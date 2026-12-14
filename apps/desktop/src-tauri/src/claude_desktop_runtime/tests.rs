use super::*;
use serde_json::json;
use std::net::TcpListener;

fn executable() -> Vec<u8> {
    let mut b = vec![0; 256]; b[..2].copy_from_slice(b"MZ"); b[60..64].copy_from_slice(&64u32.to_le_bytes());
    b[64..68].copy_from_slice(b"PE\0\0"); b[68..70].copy_from_slice(&0x8664u16.to_le_bytes()); b
}
fn fixture(root: &Path) -> (Plan, Vec<u8>) {
    let archive = zstd::encode_all(executable().as_slice(), 1).unwrap();
    let p = Plan {version: "2.1.335".into(), platform: "win32-x64".into(), checksum: format!("{:x}", Sha256::digest(&archive)), size: archive.len() as u64, bundle: false, user_data: root.to_path_buf()};
    (p, archive)
}
fn pin(p: &Plan) -> Value {
    json!({"version":p.version,"baseUrl":"https://downloads.claude.ai/claude-code-releases","manifest":{"version":p.version,"platforms":{&p.platform:{"checksum":p.checksum,"size":p.size}}}})
}
fn pack_asar(text: &str, path: &Path) {
    let h = serde_json::to_vec(&json!({"files":{".vite":{"files":{"build":{"files":{"runtime.js":{"size":text.len(),"offset":"0"}}}}}}})).unwrap();
    let mut lead = [0u8;16]; lead[4..8].copy_from_slice(&(h.len() as u32 + 8).to_le_bytes()); lead[12..16].copy_from_slice(&(h.len() as u32).to_le_bytes());
    let mut f=File::create(path).unwrap(); f.write_all(&lead).unwrap();f.write_all(&h).unwrap();f.write_all(text.as_bytes()).unwrap();
}
#[test]
fn oceanway_reads_actual_pin_not_cli_channel() {
    let t=tempfile::tempdir().unwrap();let(p,_)=fixture(t.path());let asar=t.path().join("app.asar");
    let text=format!("function pin(){{return JSON.parse('{}')}} installDirFor(){{}} sha.slice(0,12).toLowerCase()",pin(&p));
    pack_asar(&text,&asar);
    let read=plan_from_asar(&asar,"win32-x64",t.path()).unwrap();
    assert_eq!(read.checksum,p.checksum);assert_eq!(read.version,"2.1.335");
    assert!(plan_from_asar(&asar,"win32-arm64",t.path()).is_err());
    pack_asar("unknown format",&asar);assert!(plan_from_asar(&asar,"win32-x64",t.path()).is_err());
}
#[test]
fn oceanway_validates_manifest_before_constructing_paths() {
    let t=tempfile::tempdir().unwrap();let(p,_)=fixture(t.path());
    for (field,value) in [("version",json!("../escape")),("baseUrl",json!("https://other.test"))] {
        let mut v=pin(&p);v[field]=value;assert!(plan_from_manifest(&v,"win32-x64",t.path()).is_err());
    }
    let mut v=pin(&p);v["manifest"]["platforms"]["win32-x64"]["checksum"]=json!("bad");assert!(plan_from_manifest(&v,"win32-x64",t.path()).is_err());
}
#[test]
fn oceanway_matches_mac_bundle_and_windows_arm_architecture() {
    let t=tempfile::tempdir().unwrap();let(p,_)=fixture(t.path());let mut v=pin(&p);
    v["manifest"]["platforms"]["darwin-arm64"]=json!({"checksum":"a".repeat(64),"size":12,"bundle":{"checksum":"b".repeat(64),"size":24}});
    let mac=plan_from_manifest(&v,"darwin-arm64",t.path()).unwrap();assert!(mac.bundle);assert_eq!(mac.checksum,"b".repeat(64));assert_eq!(mac.filename(),"claude.app.tar.zst");
    let mut exe=executable();exe[68..70].copy_from_slice(&0xaa64u16.to_le_bytes());let path=t.path().join("Claude.exe");fs::write(&path,exe).unwrap();assert_eq!(desktop_platform(&path).unwrap(),"win32-arm64");
}
#[test]
fn oceanway_installs_atomic_cache_and_preserves_customer_data() {
    let t=tempfile::tempdir().unwrap();let(p,bytes)=fixture(t.path());let archive=t.path().join("download.zst");fs::write(&archive,bytes).unwrap();
    let history=t.path().join("claude-code-sessions/session.json");fs::create_dir_all(history.parent().unwrap()).unwrap();fs::write(&history,b"customer history").unwrap();
    fs::write(t.path().join("claude_desktop_config.json"),b"customer config").unwrap();
    let path=install_archive(&p,&archive,&AtomicBool::new(false)).unwrap();assert!(ready(&p));
    assert_eq!(fs::read_to_string(p.directory().join(".verified")).unwrap(),p.checksum);
    assert_eq!(fs::read(&history).unwrap(),b"customer history");
    assert_eq!(fs::read(t.path().join("claude_desktop_config.json")).unwrap(),b"customer config");
    fs::write(&path,executable().iter().copied().chain([42]).collect::<Vec<_>>()).unwrap();assert!(!ready(&p));
    install_archive(&p,&archive,&AtomicBool::new(false)).unwrap();assert!(ready(&p));
}
#[test]
fn oceanway_rejects_corrupt_cancelled_and_linked_installations() {
    let t=tempfile::tempdir().unwrap();let(p,bytes)=fixture(t.path());let path=t.path().join("download.zst");fs::write(&path,b"damaged").unwrap();
    assert!(install_archive(&p,&path,&AtomicBool::new(false)).is_err());assert!(!p.directory().exists());
    fs::write(&path,bytes).unwrap();assert!(install_archive(&p,&path,&AtomicBool::new(true)).is_err());assert!(!p.directory().exists());
    #[cfg(unix)] {
        let other=tempfile::tempdir().unwrap();std::os::unix::fs::symlink(other.path(),t.path().join("claude-code")).unwrap();
        assert!(install_archive(&p,&path,&AtomicBool::new(false)).is_err());assert_eq!(fs::read_dir(other.path()).unwrap().count(),0);
    }
}
#[test]
fn oceanway_mac_bundle_extracts_into_desktop_layout() {
    let t=tempfile::tempdir().unwrap();let(mut p,_)=fixture(t.path());p.bundle=true;p.platform="darwin-arm64".into();
    let mut binary=vec![0u8;256];binary[..4].copy_from_slice(&0xfeedfacfu32.to_le_bytes());binary[4..8].copy_from_slice(&0x0100000cu32.to_le_bytes());
    let mut tar=tar::Builder::new(Vec::new());let mut header=tar::Header::new_gnu();header.set_size(binary.len() as u64);header.set_mode(0o755);header.set_cksum();
    tar.append_data(&mut header,"claude.app/Contents/MacOS/claude",binary.as_slice()).unwrap();let data=tar.into_inner().unwrap();
    let compressed=zstd::encode_all(data.as_slice(),1).unwrap();p.size=compressed.len() as u64;p.checksum=format!("{:x}",Sha256::digest(&compressed));
    let archive=t.path().join("bundle.zst");fs::write(&archive,compressed).unwrap();install_archive(&p,&archive,&AtomicBool::new(false)).unwrap();assert!(ready(&p));
}
fn server(body: Vec<u8>, count: usize, status: &str) -> (String, std::thread::JoinHandle<()>) {
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();let base=format!("http://{}/",listener.local_addr().unwrap());let status=status.to_string();
    let join=std::thread::spawn(move || {
        for stream in listener.incoming().take(count) {let mut stream=stream.unwrap();stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();let mut request=[0u8;2048];let _=stream.read(&mut request);
            let header=format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\nLocation: http://127.0.0.1:1/forbidden\r\n\r\n",body.len());let _=stream.write_all(header.as_bytes());let _=stream.write_all(&body);
        }
    });(base,join)
}
#[tokio::test]
async fn oceanway_mirror_download_then_reuse_without_network() {
    let t=tempfile::tempdir().unwrap();let(p,bytes)=fixture(t.path());let(base,join)=server(bytes,1,"200 OK");let cancel=Arc::new(AtomicBool::new(false));
    ensure(p.clone(),&base,cancel.clone(),|_|{}).await.unwrap();join.join().unwrap();
    ensure(p,"http://127.0.0.1:1/",cancel,|_|{}).await.unwrap();
}
#[tokio::test]
async fn oceanway_failed_download_is_bounded_and_retryable() {
    let t=tempfile::tempdir().unwrap();let(p,_)=fixture(t.path());let(base,join)=server(b"bad".to_vec(),3,"200 OK");
    assert!(ensure(p.clone(),&base,Arc::new(AtomicBool::new(false)),|_|{}).await.is_err());join.join().unwrap();assert!(!p.directory().exists());
    assert_eq!(fs::read_dir(t.path().join("claude-code")).unwrap().count(),0);
}
#[tokio::test]
async fn oceanway_does_not_redirect_clients_to_overseas_downloads() {
    let t=tempfile::tempdir().unwrap();let(p,_)=fixture(t.path());let(base,join)=server(Vec::new(),3,"302 Found");
    assert!(ensure(p,&base,Arc::new(AtomicBool::new(false)),|_|{}).await.is_err());join.join().unwrap();
}
#[tokio::test]
async fn oceanway_cancel_interrupts_a_stalled_connection_and_cleans_partial_download() {
    let t = tempfile::tempdir().unwrap(); let (plan, _) = fixture(t.path());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    let cancel = Arc::new(AtomicBool::new(false)); let signal = cancel.clone();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 2048]; let _ = stream.read(&mut request);
        signal.store(true, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(500));
    });
    let result = tokio::time::timeout(Duration::from_secs(2), ensure(plan, &base, cancel, |_| {})).await.unwrap();
    assert!(result.unwrap_err().contains("取消"));
    server.join().unwrap();
    assert_eq!(fs::read_dir(t.path().join("claude-code")).unwrap().count(), 0);
}
