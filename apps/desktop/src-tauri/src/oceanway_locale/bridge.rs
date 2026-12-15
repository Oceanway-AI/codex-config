//! Private, short-lived connection to the specific desktop started for this request.
//! Neither an endpoint nor a script can be supplied by the webview.
use super::platform::Session;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    io::Read,
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket};

type Result<T> = std::result::Result<T, &'static str>;
const CONNECT: &str = "无法连接临时 Codex 窗口。";
const CHECK: &str = "无法确认当前 Codex 界面。";
const TIMEOUT: &str = "等待 Codex 就绪超时。";
const UNSUPPORTED: &str = "当前版本的语言设置或缓存格式不兼容，已停止修复。";
const SCRIPT: &str = include_str!("cache.js");

pub(super) fn port() -> Result<u16> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|s| s.local_addr())
        .map(|addr| addr.port())
        .map_err(|_| CONNECT)
}

#[derive(Deserialize)]
struct Target {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    url: String,
}

impl Target {
    fn main_page(&self) -> bool {
        self.kind == "page"
            && !self.id.is_empty()
            && self.id.len() <= 64
            && self.id.bytes().all(|c| c.is_ascii_hexdigit())
            && self.url.split(['?', '#']).next() == Some("app://-/index.html")
    }
}

fn connect(session: &mut Session, port: u16) -> Result<WebSocket<TcpStream>> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(2))
        .build()
        .map_err(|_| CONNECT)?;
    let deadline = Instant::now() + Duration::from_secs(22);
    let mut owned = false;
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(250));
        if !owned {
            if TcpStream::connect_timeout(&addr, Duration::from_millis(400)).is_err() {
                continue;
            }
            owned = session.owns(port);
            if !owned {
                return Err(CONNECT);
            }
        }
        let Ok(response) = client.get(format!("http://{addr}/json/list")).send() else {
            continue;
        };
        if !response.status().is_success() {
            continue;
        }
        let Ok(pages) = serde_json::from_reader::<_, Vec<Target>>(response.take(1024 * 1024))
        else {
            continue;
        };
        let Some(page) = pages.into_iter().find(Target::main_page) else {
            continue;
        };
        // Ignore advertised websocket URLs. Pin both connections to IPv4 loopback.
        let stream =
            TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|_| CONNECT)?;
        if !session.owns(port) {
            return Err(CONNECT);
        }
        stream
            .set_write_timeout(Some(Duration::from_secs(3)))
            .map_err(|_| CONNECT)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(4)))
            .map_err(|_| CONNECT)?;
        let url = format!("ws://{addr}/devtools/page/{}", page.id);
        return tungstenite::client(url, stream)
            .map(|(socket, _)| socket)
            .map_err(|_| CONNECT);
    }
    Err(TIMEOUT)
}

struct Page(WebSocket<TcpStream>);

impl Page {
    fn send(&mut self, id: u8, method: &str, params: Value) -> Result<()> {
        let request = json!({"id":id,"method":method,"params":params});
        self.0
            .send(Message::text(request.to_string()))
            .map_err(|_| CHECK)
    }

    fn wait(&mut self, id: u8, load: bool) -> Result<Value> {
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(TIMEOUT);
            }
            self.0
                .get_mut()
                .set_read_timeout(Some(left))
                .map_err(|_| CHECK)?;
            let message = self.0.read().map_err(|_| TIMEOUT)?;
            if !message.is_text() {
                continue;
            }
            let result: Value = serde_json::from_slice(&message.into_data()).map_err(|_| CHECK)?;
            if result["id"] == id {
                if result.get("error").is_some()
                    || result["result"].get("exceptionDetails").is_some()
                {
                    return Err(CHECK);
                }
                if !load {
                    return Ok(result);
                }
            }
            if load && result["method"] == "Page.loadEventFired" {
                return Ok(result);
            }
        }
    }

    fn evaluate(&mut self, repair: bool) -> Result<String> {
        let id = if repair { 1 } else { 4 };
        self.send(
            id,
            "Runtime.evaluate",
            json!({
                "expression":format!("{SCRIPT}({repair})"),"returnByValue":true
            }),
        )?;
        self.wait(id, false)?
            .pointer("/result/result/value")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or(CHECK)
    }

    fn wait_for_ui(&mut self, repair: bool) -> Result<String> {
        // Short, synchronous checks leave Codex free to finish startup. Never
        // leave a deferred write running in the window after our deadline.
        let end = Instant::now() + Duration::from_secs(22);
        let mut can_write = repair;
        loop {
            thread::sleep(Duration::from_millis(350));
            let state = self.evaluate(can_write)?;
            match state.as_str() {
                "pending" if Instant::now() < end => continue,
                "pending" => return Err(TIMEOUT),
                "unverified" if Instant::now() < end => can_write = false,
                _ => return Ok(state),
            }
        }
    }

    fn check(&mut self, repair: bool) -> Result<()> {
        let mut status = self.wait_for_ui(repair)?;
        #[cfg(test)]
        eprintln!("Codex UI check: repair={repair}, initial={status}");
        if repair && status == "reload" {
            // Let the first screen finish its startup writes before refreshing.
            thread::sleep(Duration::from_millis(1300));
            self.send(2, "Page.enable", json!({}))?;
            self.wait(2, false)?;
            self.send(3, "Page.reload", json!({}))?;
            self.wait(3, true)?;
            status = self.wait_for_ui(false)?;
        }
        match status.as_str() {
            "verified" => Ok(()),
            "unverified" => Err("未看到已翻译的控件，请先完成登录或首次引导。"),
            "unsupported" => Err(UNSUPPORTED),
            "storage" => Err("无法写入语言缓存，请检查可用空间和权限。"),
            "changed" => Err("当前账号或缓存发生变化。"),
            "inactive" => Err("重载后多语言开关仍未开启。"),
            _ => Err(CHECK),
        }
    }
}

pub(super) fn inspect(session: &mut Session, port: u16, repair: bool) -> Result<()> {
    let mut page = Page(connect(session, port)?);
    let result = page.check(repair);
    let _ = page.send(5, "Browser.close", json!({}));
    result
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

pub(super) fn repair() -> Result<()> {
    let port = port()?;
    let mut session = Session::start(port)?;
    let outcome = inspect(&mut session, port, true);
    if !session.finish() {
        return Err("未能确认临时窗口已退出，请先手动退出 Codex。");
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_matches_desktop_main_page() {
        let mut page = Target {
            id: "123AC".into(),
            kind: "page".into(),
            url: "app://-/index.html?window=1#x".into(),
        };
        assert!(page.main_page());
        for url in [
            "https://-/index.html",
            "app://-/index.html.fake",
            "app://example/index.html",
        ] {
            page.url = url.into();
            assert!(!page.main_page());
        }
        page.url = "app://-/index.html".into();
        page.id = "../other".into();
        assert!(!page.main_page());
    }
}
