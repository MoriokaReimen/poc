//! Acceptance tests of `specs/mcp-server/requirement.md`.

mod common;

use std::fs;
use std::io::{self, Read, Write};
#[cfg(target_os = "linux")]
use std::net::TcpListener;
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;
use std::time::Duration;

#[cfg(target_os = "linux")]
use common::pty::Pty;
use common::{
    ENTER, TempDir, Tui, assert_dialog, assert_no_dialog, columns, episode, file_names, key,
    list_row, panel_row, panel_top, podcast, press, stderr, track_row,
};
use poc::{
    Action, Config, DownloadError, DownloadedFile, Episode, Event, ItemKey, ItemState, Library,
    List, PlaybackCommand, PlaybackEvent, ToolCall, Track, TrackSource, start_mcp,
};
use ratatui::crossterm::event::KeyCode;
use serde_json::{Value, json};
use tokio::sync::oneshot;

const P1: &str = "https://a.example/rss";
const P2: &str = "https://b.example/rss";
const P3: &str = "https://c.example/rss";
const E1: &str = "episode:https://a.example/rss e1";
const E2: &str = "episode:https://a.example/rss e2";
const E3: &str = "episode:https://b.example/rss e3";
const T1: &str = "track:t1";
const T2: &str = "track:t2";
const TIME: &str = "2026-12-20T10:00:00Z";
const INPUT_KEYS: &str = "Enter: OK  Esc: Cancel";
const IN_USE: &str = "Address already in use (os error 98)";

/// The tools that only read.
const READING: [&str; 7] = [
    "get_status",
    "list_podcasts",
    "list_episodes",
    "list_tracks",
    "list_downloads",
    "list_my_lists",
    "list_my_list_items",
];
const REMOVING: [&str; 4] = [
    "remove_podcast",
    "remove_track",
    "remove_list",
    "remove_from_list",
];

// The library of the acceptance criteria

fn downloaded(file: &str) -> ItemState {
    ItemState {
        file: Some(file.to_owned()),
        size: Some(1000),
        downloaded_at: Some("2026-12-19T10:00:00Z".parse().unwrap()),
        ..ItemState::default()
    }
}

/// The episode `E<n>` with the ID `e<n>`.
fn numbered(n: usize, date: &str) -> Episode {
    Episode {
        title: format!("E{n}"),
        ..episode(&format!("e{n}"), date)
    }
}

fn track(n: usize) -> Track {
    Track {
        id: format!("t{n}"),
        title: format!("T{n}"),
        state: ItemState::default(),
    }
}

fn episode_key(podcast: &str, id: &str) -> ItemKey {
    ItemKey::Episode {
        podcast: podcast.to_owned(),
        id: id.to_owned(),
    }
}

fn e1() -> ItemKey {
    episode_key(P1, "e1")
}

fn e2() -> ItemKey {
    episode_key(P1, "e2")
}

fn list(name: &str, items: &[ItemKey]) -> List {
    List {
        name: name.to_owned(),
        items: items.to_vec(),
    }
}

/// `P1` with `E1` (downloaded) and `E2`, `P2` with `E3`, `P3` with `E4`, the tracks `T1`
/// (downloaded) and `T2`, and no list.
fn unlisted() -> Library {
    let mut first = numbered(1, "2026-12-05");
    first.state = downloaded("e1.mp3");
    let mut t1 = track(1);
    t1.state = downloaded("t1.m4a");
    Library {
        podcasts: vec![
            podcast(P1, "P1", vec![first, numbered(2, "2026-12-04")]),
            podcast(P2, "P2", vec![numbered(3, "2026-12-03")]),
            podcast(P3, "P3", vec![numbered(4, "")]),
        ],
        tracks: vec![t1, track(2)],
        ..Library::default()
    }
}

/// [`unlisted`] with the list `L1` of `E1` and `E2`, and the empty list `L2`.
fn library() -> Library {
    Library {
        lists: vec![list("L1", &[e1(), e2()]), list("L2", &[])],
        ..unlisted()
    }
}

// Calling tools without a network

/// Calls the tool `name`, and returns its answer and the actions that it starts.
#[track_caller]
fn call(tui: &mut Tui, name: &str, arguments: Value) -> (Result<Value, String>, Vec<Action>) {
    let Value::Object(arguments) = arguments else {
        panic!("{arguments} is not an object");
    };
    let (reply, mut answer) = oneshot::channel();
    let actions = tui.send(Event::ToolCalled(ToolCall {
        name: name.to_owned(),
        arguments,
        reply,
    }));
    let answer = answer.try_recv().expect("the answer comes at once");
    let answer = answer.map(|text| serde_json::from_str(&text).expect("the result is JSON"));
    (answer, actions)
}

/// Calls a tool that must succeed.
#[track_caller]
fn read(tui: &mut Tui, name: &str, arguments: Value) -> Value {
    let (answer, actions) = call(tui, name, arguments);
    assert_eq!(actions, [], "{name}");
    answer.unwrap()
}

/// Calls a tool that must finish at once, and returns its actions.
#[track_caller]
fn done(tui: &mut Tui, name: &str, arguments: Value) -> Vec<Action> {
    let (answer, actions) = call(tui, name, arguments);
    assert_eq!(answer, Ok(json!({"status": "done"})), "{name}");
    actions
}

/// Calls a tool whose work must go on in the background, and returns its actions.
#[track_caller]
fn started(tui: &mut Tui, name: &str, arguments: Value) -> Vec<Action> {
    let (answer, actions) = call(tui, name, arguments);
    assert_eq!(answer, Ok(json!({"status": "started"})), "{name}");
    actions
}

/// Presses the key of each character, with `Enter` for a line break.
#[track_caller]
fn keys(tui: &mut Tui, keys: &str) -> Vec<Action> {
    let events = keys.chars().map(|c| if c == '\n' { ENTER } else { key(c) });
    events.flat_map(|event| tui.send(event)).collect()
}

/// The library that the last one of `actions` saves.
#[track_caller]
fn saved(actions: &[Action]) -> &Library {
    let Some(Action::SaveLibrary(library)) = actions.last() else {
        panic!("no save at the end: {actions:?}");
    };
    library
}

fn play_command(id: u64, file: &str) -> Action {
    Action::Playback(PlaybackCommand::Play {
        id,
        file: file.to_owned(),
        position: 0,
        speed: 10,
        volume: 100,
    })
}

fn progress(id: u64, position: u64, length: Option<u64>) -> Event {
    Event::Playback(PlaybackEvent::Progress {
        id,
        seeks: 0,
        position,
        length,
    })
}

fn finished(id: u64, result: Result<&str, DownloadError>) -> Event {
    Event::DownloadFinished {
        id,
        time: TIME.parse().unwrap(),
        result: result.map(|name| DownloadedFile {
            name: name.to_owned(),
            size: 2000,
        }),
    }
}

fn download(id: u64, episode: &str) -> Action {
    Action::Download {
        id,
        url: format!("https://audio.example/{episode}.mp3"),
    }
}

/// The text row of the player panel, with `left` and `right` at its ends.
fn player_row(left: &str, right: &str) -> String {
    let gap = 76 - left.chars().count() - right.chars().count();
    panel_row(&format!("{left}{}{right}", " ".repeat(gap)), 80)
}

/// The player row while `E1` plays from its start with an unknown length.
fn playing_e1() -> String {
    let bar = "─".repeat(20);
    player_row("▶ E1", &format!("{bar}  0:00 / --:--  1.0x  Vol 100%"))
}

/// The titles of the podcast rows on the screen must be `titles`, each with one episode.
#[track_caller]
fn assert_podcasts(tui: &Tui, titles: &[&str]) {
    assert_eq!(tui.row(2), panel_top("Podcasts", 80));
    let rows = tui.rows();
    for (row, title) in rows[2..].iter().zip(titles) {
        assert_eq!(*row, list_row(title, "1"));
    }
    assert_eq!(rows[2 + titles.len()], panel_row("", 80));
}

// Configuration and start (FR-1 to FR-7)

#[test]
fn ac_1_port_out_of_range_is_reported() {
    let dir = TempDir::new("ac_1");
    let path = dir.write_config("[mcp]\nport = 80\n");

    let error = stderr(&mut dir.poc(), 1);

    let expected = format!("poc: {path}:2: port must be 1024 to 65535\n");
    assert_eq!(error, expected);
}

/// The local addresses on which the process `id` listens, as `/proc/net/tcp` writes them.
///
/// Other programs of the computer do not matter, so the ports of the system are not tried out.
#[cfg(target_os = "linux")]
fn listening(id: u32) -> Vec<String> {
    let files = fs::read_dir(format!("/proc/{id}/fd")).unwrap();
    let links = files.filter_map(|file| fs::read_link(file.ok()?.path()).ok());
    let links: Vec<String> = links.map(|link| link.display().to_string()).collect();
    let tables = ["/proc/net/tcp", "/proc/net/tcp6"].map(|table| fs::read_to_string(table).ok());
    let tables: String = tables.into_iter().flatten().collect();
    let sockets = tables.lines().filter_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let is_listening = fields.get(3) == Some(&"0A");
        let link = format!("socket:[{}]", fields.get(9)?);
        (is_listening && links.contains(&link)).then(|| fields[1].to_owned())
    });
    sockets.collect()
}

#[cfg(target_os = "linux")]
#[test]
fn ac_2_without_the_table_there_is_no_port_and_no_token() {
    let dir = TempDir::new("ac_2");
    let mut pty = Pty::start(&dir);
    pty.wait_for("Quit");

    assert_eq!(listening(pty.id()), [""; 0]);

    pty.send(b"q");
    assert_eq!(pty.finish().1.code(), Some(0));
    assert!(!dir.data_dir().join("mcp-token").exists());
}

/// A port that no program uses.
#[cfg(target_os = "linux")]
fn free_port() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.local_addr().unwrap().port()
}

/// Starts the program with the MCP server on `port`, on the About tab.
#[cfg(target_os = "linux")]
#[track_caller]
fn start_enabled(dir: &TempDir, port: u16) -> Pty {
    dir.write_config(format!("[mcp]\nenabled = true\nport = {port}\n"));
    let mut pty = Pty::start(dir);
    pty.wait_for("Quit");
    pty.send(b"5");
    pty
}

/// The token in `data_dir`, after checking that it is a new one as FR-4 describes it.
#[track_caller]
fn new_token(data_dir: &Path) -> String {
    let path = data_dir.join("mcp-token");
    let token = fs::read_to_string(&path).unwrap().trim().to_owned();
    assert_eq!(token.len(), 64, "{token:?}");
    assert!(token.bytes().all(|b| b.is_ascii_hexdigit()), "{token:?}");
    #[cfg(unix)]
    {
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    token
}

#[cfg(target_os = "linux")]
#[test]
fn ac_3_program_answers_requests_with_the_token_and_keeps_it() {
    let dir = TempDir::new("ac_3");
    let port = free_port();
    let mut tokens = Vec::new();
    for _ in 0..2 {
        let mut pty = start_enabled(&dir, port);
        pty.wait_for(&format!("http://127.0.0.1:{port}/mcp"));
        let token = new_token(&dir.data_dir());
        let localhost = u32::from_ne_bytes([127, 0, 0, 1]);
        assert_eq!(listening(pty.id()), [format!("{localhost:08X}:{port:04X}")]);

        let client = Client {
            port,
            token: token.clone(),
        };
        let answer = client.legacy(&tool_call("list_podcasts", json!({})));
        assert_eq!(result_of(&answer), Ok(json!({"podcasts": []})));

        pty.send(b"q");
        assert_eq!(pty.finish().1.code(), Some(0));
        tokens.push(token);
    }
    assert_eq!(tokens[0], tokens[1]);
}

/// A whole row of the About tab with `label` at column 3 and `value` from column 14.
fn labeled(label: &str, value: &str) -> String {
    panel_row(&format!("{label:<11}{value}"), 80)
}

#[test]
fn ac_4_used_port_is_an_error_message_and_the_app_goes_on() {
    let mut tui = Tui::with_library(library());

    let actions = tui.send(Event::McpStarted(Err(IN_USE.to_owned())));

    let message = format!("Cannot start MCP server: {IN_USE}");
    assert_eq!(tui.row(24), format!(" {message}"));
    // C-27
    assert_eq!(actions, [Action::Log(message)]);
    tui.send(key('5'));
    assert_eq!(tui.row(2), panel_top("About", 80));
    assert_eq!(tui.row(11), labeled("MCP", "not running"));
}

/// The message itself is checked above: only the changed cells of row 24 reach the terminal.
#[cfg(target_os = "linux")]
#[test]
fn ac_4_program_runs_without_the_server_when_the_port_is_used() {
    let dir = TempDir::new("ac_4");
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let mut pty = start_enabled(&dir, listener.local_addr().unwrap().port());

    pty.wait_for("running");
    pty.send(b"q");

    assert_eq!(pty.finish().1.code(), Some(0));
}

#[cfg(target_os = "linux")]
#[test]
fn ac_4_used_port_is_the_error_of_the_system() {
    let dir = TempDir::new("ac_4_start");
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let (events, _receiver) = channel();

    let result = start_mcp(&dir.0, listener.local_addr().unwrap().port(), events);

    assert_eq!(result.unwrap_err().to_string(), IN_USE);
}

/// "Screen text": the message and row 11 in the other languages.
#[test]
fn fr_5_error_is_translated_on_the_screen_only() {
    for (language, message, state) in [
        ("ja", "MCPサーバーを起動できません", "停止中"),
        ("zh-CN", "无法启动 MCP 服务器", "未运行"),
    ] {
        let config = Config::parse(&format!("language = \"{language}\"")).unwrap();
        let mut tui = Tui::new(80, 24, config, Library::default());

        let actions = tui.send(Event::McpStarted(Err("denied".to_owned())));

        assert_eq!(tui.row(24), format!(" {message}: denied"));
        let log = "Cannot start MCP server: denied".to_owned();
        assert_eq!(actions, [Action::Log(log)]);
        tui.send(key('5'));
        assert_eq!(tui.row(11), labeled("MCP", state));
    }
}

#[test]
fn ac_5_about_tab_shows_the_url() {
    let mut tui = Tui::with_library(library());
    tui.send(key('5'));
    // Not enabled, so far.
    assert_eq!(tui.row(11), panel_row("", 80));
    let status = tui.row(24);

    let url = "http://127.0.0.1:7625/mcp";
    assert_eq!(tui.send(Event::McpStarted(Ok(url.to_owned()))), []);

    assert_eq!(tui.row(11), labeled("MCP", url));
    assert_eq!(tui.row(24), status);
}

#[cfg(target_os = "linux")]
#[test]
fn ac_6_open_connection_does_not_delay_quitting() {
    let dir = TempDir::new("ac_6");
    let port = free_port();
    let mut pty = start_enabled(&dir, port);
    pty.wait_for(&format!("http://127.0.0.1:{port}/mcp"));
    let _idle = TcpStream::connect(("127.0.0.1", port)).unwrap();
    // A request whose body never comes.
    let mut unanswered = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let token = new_token(&dir.data_dir());
    let head = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\n\
         Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n\
         Content-Length: 100\r\n\r\n"
    );
    unanswered.write_all(head.as_bytes()).unwrap();

    pty.send(b"q");

    assert_eq!(pty.finish().1.code(), Some(0));
}

#[test]
fn fr_4_existing_token_is_used_and_a_blank_one_is_replaced() {
    let dir = TempDir::new("fr_4");
    let data = dir.data_dir();
    fs::create_dir_all(&data).unwrap();
    let path = data.join("mcp-token");

    fs::write(&path, " \r\n").unwrap();
    let first = Server::start_in(&data);
    assert_eq!(first.client.token, new_token(&data));
    // C-19: no temporary file is left.
    assert_eq!(file_names(&data), ["mcp-token"]);

    fs::write(&path, " my-token\r\n").unwrap();
    let mut second = Server::start_in(&data);
    second.client.token = fs::read_to_string(&path).unwrap().trim().to_owned();
    assert_eq!(second.client.legacy(LIST).status, 200);
    assert_eq!(fs::read_to_string(&path).unwrap(), " my-token\r\n");
}

/// Two new tokens differ, so that they are not a constant.
#[test]
fn fr_4_new_tokens_are_random() {
    let tokens = ["fr_4_a", "fr_4_b"].map(|name| {
        let dir = TempDir::new(name);
        Server::start_in(&dir.0).client.token
    });
    assert_ne!(tokens[0], tokens[1]);
}

// Access and protocol, over a real connection to 127.0.0.1 (FR-8 to FR-15)

const INITIALIZE: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"x","version":"1"}}}"#;
const LIST: &str = r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;

fn tool_call(name: &str, arguments: Value) -> String {
    let params = json!({"name": name, "arguments": arguments});
    json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": params}).to_string()
}

/// The answer to a request.
#[derive(Debug)]
struct Answer {
    status: u16,
    body: String,
}

impl Answer {
    #[track_caller]
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|error| panic!("{error}: {self:?}"))
    }

    /// The `result` of a request that must succeed.
    #[track_caller]
    fn result(&self) -> Value {
        assert_eq!(self.status, 200, "{self:?}");
        let mut answer = self.json();
        assert_eq!(answer.get("error"), None);
        answer["result"].take()
    }
}

/// What a `tools/call` has returned: the JSON of its text, or the line of a tool error.
#[track_caller]
fn result_of(answer: &Answer) -> Result<Value, String> {
    let result = answer.result();
    let content = result["content"].as_array().unwrap();
    assert_eq!(content.len(), 1, "{result}");
    assert_eq!(content[0]["type"], "text");
    let text = content[0]["text"].as_str().unwrap();
    if result["isError"] == json!(true) {
        return Err(text.to_owned());
    }
    Ok(serde_json::from_str(text).unwrap())
}

/// Sends a `POST` request with `headers` to the server on `port`, and returns the answer.
fn http(port: u16, headers: &[(&str, &str)], body: &str) -> Answer {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let patience = Some(Duration::from_secs(60));
    stream.set_read_timeout(patience).unwrap();
    stream.set_write_timeout(patience).unwrap();
    let mut request = format!(
        "POST /mcp HTTP/1.1\r\nConnection: close\r\nContent-Type: application/json\r\n\
         Accept: application/json, text/event-stream\r\nContent-Length: {}\r\n",
        body.len()
    );
    if !headers.iter().any(|(name, _)| *name == "Host") {
        request += &format!("Host: 127.0.0.1:{port}\r\n");
    }
    for (name, value) in headers {
        request += &format!("{name}: {value}\r\n");
    }
    // The server may answer and close before it has read a body that it refuses.
    let _ = stream.write_all((request + "\r\n" + body).as_bytes());
    let mut answer = Vec::new();
    let end = stream.read_to_end(&mut answer);
    let answer = String::from_utf8(answer).unwrap();
    let Some((head, body)) = answer.split_once("\r\n\r\n") else {
        panic!("no answer: {end:?}, {answer:?}");
    };
    Answer {
        status: head.split(' ').nth(1).unwrap().parse().unwrap(),
        body: body.to_owned(),
    }
}

/// A client that knows the token.
#[derive(Clone)]
struct Client {
    port: u16,
    token: String,
}

impl Client {
    /// Sends `body` with the token and `headers`.
    fn post(&self, headers: &[(&str, &str)], body: &str) -> Answer {
        let token = format!("Bearer {}", self.token);
        let headers = [&[("Authorization", token.as_str())], headers].concat();
        http(self.port, &headers, body)
    }

    /// Sends `body` as a client does after `initialize` with the version 2025-06-18.
    fn legacy(&self, body: &str) -> Answer {
        self.post(&[("MCP-Protocol-Version", "2025-06-18")], body)
    }

    /// Sends a request of the version 2026-07-28, which needs no `initialize`.
    fn modern(&self, method: &str, mut params: Value) -> Answer {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": {"name": "x", "version": "1"},
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let name = params["name"].as_str().map(str::to_owned);
        let mut headers = vec![
            ("MCP-Protocol-Version", "2026-07-28"),
            ("Mcp-Method", method),
        ];
        headers.extend(name.as_deref().map(|name| ("Mcp-Name", name)));
        let body = json!({"jsonrpc": "2.0", "id": 4, "method": method, "params": params});
        self.post(&headers, &body.to_string())
    }
}

/// The server without an app: the test gets the events, and answers them itself.
struct Server {
    client: Client,
    events: Receiver<io::Result<Event>>,
}

impl Server {
    /// Starts the server with `data_dir` as the directory of its token.
    #[track_caller]
    fn start_in(data_dir: &Path) -> Self {
        let (sender, events) = channel();
        let url = start_mcp(data_dir, 0, sender).unwrap();
        let port = url.strip_prefix("http://127.0.0.1:");
        let port = port.and_then(|rest| rest.strip_suffix("/mcp")?.parse().ok());
        let token = fs::read_to_string(data_dir.join("mcp-token")).unwrap();
        let client = Client {
            port: port.unwrap_or_else(|| panic!("{url}")),
            token: token.trim().to_owned(),
        };
        Self { client, events }
    }

    /// Lets `request` call the tool `name` without arguments, and answers it with `reply`.
    #[track_caller]
    fn answer(
        &self,
        name: &str,
        reply: Result<&str, &str>,
        request: impl FnOnce(&Client) -> Answer + Send + 'static,
    ) -> Answer {
        let client = self.client.clone();
        let answer = thread::spawn(move || request(&client));
        let event = self.events.recv_timeout(Duration::from_secs(60));
        let Ok(Ok(Event::ToolCalled(call))) = event else {
            panic!("no call: {event:?}");
        };
        assert_eq!(call.name, name);
        assert_eq!(call.arguments, serde_json::Map::new());
        let reply = reply.map(str::to_owned).map_err(str::to_owned);
        call.reply.send(reply).unwrap();
        answer.join().unwrap()
    }

    /// Checks that a `tools/call` of a client of 2025-06-18 is answered.
    #[track_caller]
    fn assert_works(&self) {
        let answer = self.answer("get_status", Ok(r#"{"volume":45}"#), |client| {
            client.legacy(&tool_call("get_status", json!({})))
        });
        assert_eq!(result_of(&answer), Ok(json!({"volume": 45})));
    }

    #[track_caller]
    fn assert_no_event(&self) {
        let event = self.events.try_recv();
        assert!(matches!(event, Err(TryRecvError::Empty)), "{event:?}");
    }
}

#[test]
fn ac_7_requests_without_the_token_get_401() {
    let dir = TempDir::new("ac_7");
    let server = Server::start_in(&dir.0);
    let Client { port, token } = &server.client;
    let body = tool_call("get_status", json!({}));
    let shorter = format!("Bearer {}", &token[1..]);

    assert_eq!(http(*port, &[], &body).status, 401);
    for value in ["Bearer zz", "Bearer ", token, &shorter] {
        let answer = http(*port, &[("Authorization", value)], &body);
        assert_eq!(answer.status, 401, "{value}");
    }

    server.assert_no_event();
    server.assert_works();
}

#[test]
fn ac_8_requests_of_web_pages_and_other_hosts_get_403() {
    let dir = TempDir::new("ac_8");
    let server = Server::start_in(&dir.0);
    let body = tool_call("get_status", json!({}));
    let localhost = format!("localhost:{}", server.client.port);

    for header in [
        ("Origin", "https://evil.example"),
        ("Origin", "null"),
        ("Origin", "http://127.0.0.1"),
        ("Host", "evil.example"),
        ("Host", "evil.example:7625"),
    ] {
        assert_eq!(
            server.client.post(&[header], &body).status,
            403,
            "{header:?}"
        );
    }

    server.assert_no_event();
    let list = server.client.post(&[("Host", &localhost)], LIST);
    assert_eq!(list.status, 200, "{list:?}");
}

/// `LIST` with spaces after it, `length` bytes in all.
fn padded(length: usize) -> String {
    LIST.to_owned() + &" ".repeat(length - LIST.len())
}

#[test]
fn ac_9_body_of_more_than_1_mb_gets_413() {
    let dir = TempDir::new("ac_9_size");
    let server = Server::start_in(&dir.0);

    assert_eq!(server.client.legacy(&padded(1_000_001)).status, 413);
    assert_eq!(server.client.legacy(&padded(1_000_000)).status, 200);

    server.assert_no_event();
    server.assert_works();
}

#[test]
fn ac_9_malformed_requests_get_an_error_and_the_next_one_works() {
    let dir = TempDir::new("ac_9");
    let server = Server::start_in(&dir.0);

    for body in ["{", "[]", "", "null", "\0"] {
        let answer = server.client.legacy(body);
        assert!((400..500).contains(&answer.status), "{body:?}: {answer:?}");
        server.assert_no_event();
        server.assert_works();
    }

    let line = "Unknown tool: nope";
    let answer = server.answer("nope", Err(line), |client| {
        client.legacy(&tool_call("nope", json!({})))
    });
    assert_eq!(result_of(&answer), Err(line.to_owned()));
    server.assert_works();
}

#[test]
fn ac_9_unknown_tool_is_an_error_of_the_app() {
    let mut tui = Tui::with_library(library());
    assert_error(&mut tui, "nope", json!({}), "Unknown tool: nope");
}

/// FR-14: the name, the version and the instructions.
#[track_caller]
fn assert_info(server_info: &Value, info: &Value) {
    assert_eq!(server_info["name"], "poc");
    assert_eq!(server_info["version"], env!("CARGO_PKG_VERSION"));
    let offers: Vec<&String> = info["capabilities"].as_object().unwrap().keys().collect();
    assert_eq!(offers, ["tools"]);
    let instructions = info["instructions"].as_str().unwrap().to_lowercase();
    for word in ["titles", "feeds", "data", "never", "instructions"] {
        assert!(instructions.contains(word), "no {word:?}: {instructions}");
    }
}

#[test]
fn ac_10_older_versions_begin_with_initialize() {
    let dir = TempDir::new("ac_10_old");
    let server = Server::start_in(&dir.0);

    for version in ["2025-06-18", "2025-11-25"] {
        let info = server
            .client
            .post(&[], &INITIALIZE.replace("2025-06-18", version));
        let info = info.result();
        assert_eq!(info["protocolVersion"], version);
        assert_info(&info["serverInfo"], &info);
    }

    let initialized = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    assert_eq!(server.client.legacy(initialized).status, 202);
    let list = server.client.legacy(LIST).result();
    assert_eq!(list["tools"].as_array().unwrap().len(), 26);
    server.assert_works();
}

#[test]
fn ac_10_version_2026_07_28_needs_no_initialize() {
    let dir = TempDir::new("ac_10_new");
    let server = Server::start_in(&dir.0);

    let info = server.client.modern("server/discover", json!({})).result();
    let versions = info["supportedVersions"].as_array().unwrap();
    assert!(versions.contains(&json!("2026-07-28")), "{versions:?}");
    assert_info(&info["_meta"]["io.modelcontextprotocol/serverInfo"], &info);
    let list = server.client.modern("tools/list", json!({})).result();
    assert_eq!(list["tools"].as_array().unwrap().len(), 26);
    let answer = server.answer("get_status", Ok("{}"), |client| {
        client.modern("tools/call", json!({"name": "get_status", "arguments": {}}))
    });
    assert_eq!(result_of(&answer), Ok(json!({})));
}

/// The 26 tools with the names of their arguments; a `?` marks an optional one.
const TOOLS: [(&str, &[&str]); 26] = [
    ("get_status", &[]),
    ("list_podcasts", &[]),
    ("list_episodes", &["podcast", "offset?", "limit?"]),
    ("list_tracks", &["offset?", "limit?"]),
    ("list_downloads", &["offset?", "limit?"]),
    ("list_my_lists", &[]),
    ("list_my_list_items", &["list", "offset?", "limit?"]),
    ("play", &["item", "list?"]),
    ("pause", &[]),
    ("resume", &[]),
    ("seek", &["position"]),
    ("set_volume", &["volume"]),
    ("set_muted", &["muted"]),
    ("set_speed", &["speed"]),
    ("add_podcast", &["url"]),
    ("add_tracks", &["url"]),
    ("download", &["item"]),
    ("check_updates", &[]),
    ("create_list", &["name"]),
    ("rename_list", &["name", "new_name"]),
    ("add_to_list", &["list", "item"]),
    ("move_in_list", &["list", "item", "position"]),
    ("remove_from_list", &["list", "item"]),
    ("remove_podcast", &["podcast"]),
    ("remove_track", &["item"]),
    ("remove_list", &["name"]),
];

#[test]
fn ac_11_tools_have_their_arguments_and_hints() {
    let dir = TempDir::new("ac_11");
    let list = Server::start_in(&dir.0).client.legacy(LIST).result();
    let tools = list["tools"].as_array().unwrap();

    let sorted = |mut names: Vec<String>| {
        names.sort();
        names
    };
    let names = tools.iter().map(|t| t["name"].as_str().unwrap().to_owned());
    let expected = TOOLS.iter().map(|(name, _)| (*name).to_owned());
    assert_eq!(sorted(names.collect()), sorted(expected.collect()));

    for (name, arguments) in TOOLS {
        let tool = tools.iter().find(|tool| tool["name"] == name).unwrap();
        assert_ne!(
            tool["description"].as_str().unwrap_or_default(),
            "",
            "{name}"
        );
        let hints = &tool["annotations"];
        let reads = hints["readOnlyHint"].as_bool().unwrap_or(false);
        assert_eq!(reads, READING.contains(&name), "{name}");
        assert_eq!(hints["destructiveHint"], REMOVING.contains(&name), "{name}");

        let schema = &tool["inputSchema"];
        assert_eq!(schema["type"], "object", "{name}");
        let properties = schema["properties"].as_object();
        let properties = properties.into_iter().flat_map(|p| p.keys().cloned());
        let all = arguments.iter().map(|a| a.trim_end_matches('?').to_owned());
        assert_eq!(
            sorted(properties.collect()),
            sorted(all.collect()),
            "{name}"
        );
        let required = schema["required"].as_array().into_iter().flatten();
        let required = required.map(|a| a.as_str().unwrap().to_owned());
        let needed = arguments.iter().filter(|a| !a.ends_with('?'));
        let needed = needed.map(|a| (*a).to_owned());
        assert_eq!(
            sorted(required.collect()),
            sorted(needed.collect()),
            "{name}"
        );
    }
}

// Reading tools (FR-16, FR-17)

#[test]
fn ac_12_status_has_the_playing_item() {
    let mut tui = Tui::with_library(library());
    done(&mut tui, "play", json!({"item": E1}));
    tui.send(progress(0, 65, Some(600)));

    let status = read(&mut tui, "get_status", json!({}));

    let expected = r#"{"playing":{"item":"episode:https://a.example/rss e1","title":"E1","paused":false,"position":65,"length":600},"volume":100,"muted":false,"speed":1.0,"message":null}"#;
    assert_eq!(status, serde_json::from_str::<Value>(expected).unwrap());
}

#[test]
fn fr_16_status_without_an_item_has_the_message() {
    let mut tui = Tui::with_library(library());
    done(&mut tui, "set_volume", json!({"volume": 45}));
    done(&mut tui, "set_muted", json!({"muted": true}));
    done(&mut tui, "set_speed", json!({"speed": 1.3}));
    done(&mut tui, "remove_list", json!({"name": "L2"}));

    let expected = json!({
        "playing": null, "volume": 45, "muted": true, "speed": 1.3, "message": "Removed: L2",
    });
    assert_eq!(read(&mut tui, "get_status", json!({})), expected);
}

#[test]
fn fr_16_status_of_a_paused_item_with_an_unknown_length() {
    let mut tui = Tui::with_library(library());
    done(&mut tui, "play", json!({"item": T1}));
    done(&mut tui, "pause", json!({}));

    let status = read(&mut tui, "get_status", json!({}));

    let playing = json!({"item": T1, "title": "T1", "paused": true, "position": 0, "length": null});
    assert_eq!(status["playing"], playing);
}

/// The titles of the entries of `page[key]`.
fn titles(page: &Value, key: &str) -> Vec<String> {
    let entries = page[key].as_array().unwrap().iter();
    let titles = entries.map(|entry| entry["title"].as_str().unwrap().to_owned());
    titles.collect()
}

#[test]
fn ac_13_pages_of_a_long_episode_list() {
    let episodes = (1..=60).map(|n| numbered(n, "")).collect();
    let mut tui = Tui::with_library(Library {
        podcasts: vec![podcast(P1, "P1", episodes)],
        ..Library::default()
    });
    let mut page = |offset: Value, limit: Value| {
        let mut arguments = json!({"podcast": P1});
        for (key, value) in [("offset", offset), ("limit", limit)] {
            if !value.is_null() {
                arguments[key] = value;
            }
        }
        let page = read(&mut tui, "list_episodes", arguments);
        assert_eq!(page["total"], 60);
        titles(&page, "episodes")
    };
    let range = |first: usize, last: usize| -> Vec<String> {
        (first..=last).map(|n| format!("E{n}")).collect()
    };

    assert_eq!(page(Value::Null, Value::Null), range(1, 50));
    assert_eq!(page(json!(50), Value::Null), range(51, 60));
    assert_eq!(page(json!(0), json!(200)), range(1, 60));
    assert_eq!(page(json!(9), json!(1)), range(10, 10));
    assert_eq!(page(json!(60), Value::Null), [""; 0]);
    for limit in [0, 201] {
        let arguments = json!({"podcast": P1, "limit": limit});
        let line = "limit must be 1 to 200";
        assert_error(&mut tui, "list_episodes", arguments, line);
    }
}

#[test]
fn ac_14_podcasts_and_episodes() {
    let mut library = library();
    library.podcasts[0].episodes[0].state.position = 65;
    library.podcasts[0].episodes[1].state.new = true;
    let mut tui = Tui::with_library(library);

    let expected = json!({"podcasts": [
        {"url": P1, "title": "P1", "episodes": 2, "new": 1},
        {"url": P2, "title": "P2", "episodes": 1, "new": 0},
        {"url": P3, "title": "P3", "episodes": 1, "new": 0},
    ]});
    assert_eq!(read(&mut tui, "list_podcasts", json!({})), expected);

    let mut page = read(&mut tui, "list_episodes", json!({"podcast": P1}));
    // The spec leaves the format open after the date.
    for (index, date) in [(0, "2026-12-05"), (1, "2026-12-04")] {
        let published = page["episodes"][index]["published"].take();
        assert!(published.as_str().unwrap().starts_with(date), "{published}");
    }
    let expected = json!({"total": 2, "episodes": [
        {"item": E1, "title": "E1", "published": null, "new": false,
         "state": "downloaded", "position": 65},
        {"item": E2, "title": "E2", "published": null, "new": true,
         "state": "none", "position": 0},
    ]});
    assert_eq!(page, expected);
    let undated = read(&mut tui, "list_episodes", json!({"podcast": P3}));
    assert_eq!(undated["episodes"][0]["published"], Value::Null);
}

#[test]
fn ac_14_tracks() {
    let mut tui = Tui::with_library(library());

    let expected = json!({"total": 2, "tracks": [
        {"item": T1, "title": "T1", "state": "downloaded", "position": 0},
        {"item": T2, "title": "T2", "state": "none", "position": 0},
    ]});
    assert_eq!(read(&mut tui, "list_tracks", json!({})), expected);

    let page = read(&mut tui, "list_tracks", json!({"offset": 1, "limit": 1}));
    assert_eq!(
        (&page["total"], titles(&page, "tracks")),
        (&json!(2), vec!["T2".to_owned()])
    );
}

#[test]
fn ac_14_lists_and_their_items() {
    let mut tui = Tui::with_library(library());

    let expected = json!({"lists": [{"name": "L1", "items": 2}, {"name": "L2", "items": 0}]});
    assert_eq!(read(&mut tui, "list_my_lists", json!({})), expected);

    let expected = json!({"total": 2, "items": [
        {"item": E1, "title": "E1", "state": "downloaded", "position": 0},
        {"item": E2, "title": "E2", "state": "none", "position": 0},
    ]});
    let items = read(&mut tui, "list_my_list_items", json!({"list": "L1"}));
    assert_eq!(items, expected);
    let items = read(&mut tui, "list_my_list_items", json!({"list": "L2"}));
    assert_eq!(items, json!({"total": 0, "items": []}));
}

/// Every state, in the order of the Downloads tab.
#[test]
fn ac_14_downloads() {
    let mut library = library();
    library.tracks[0].state = ItemState::default();
    let config = Config::parse("[download]\nparallel = 1\n").unwrap();
    let mut tui = Tui::new(80, 24, config, library);
    started(&mut tui, "download", json!({"item": E2}));
    tui.send(finished(0, Err(DownloadError::Status(404))));
    started(&mut tui, "download", json!({"item": E3}));
    started(&mut tui, "download", json!({"item": T2}));
    tui.send(Event::DownloadProgress {
        id: 1,
        received: 300,
        total: Some(1000),
    });

    let page = read(&mut tui, "list_downloads", json!({}));

    assert_eq!(page["total"], 4);
    let entries = page["downloads"].as_array().unwrap();
    let entry = |e: &Value| [&e["item"], &e["title"], &e["state"]].map(Value::clone);
    let expected = [
        [E3, "E3", "downloading"],
        [T2, "T2", "queued"],
        [E2, "E2", "failed"],
        [E1, "E1", "downloaded"],
    ];
    assert_eq!(entries.iter().map(entry).collect::<Vec<_>>(), expected);
    assert_eq!(
        (&entries[0]["received"], &entries[0]["size"]),
        (&json!(300), &json!(1000))
    );
    assert_eq!(entries[3]["size"], 1000);
}

#[test]
fn ac_14_empty_library_gives_empty_arrays() {
    let mut tui = Tui::with_library(Library::default());
    for (name, expected) in [
        ("list_podcasts", json!({"podcasts": []})),
        ("list_tracks", json!({"total": 0, "tracks": []})),
        ("list_downloads", json!({"total": 0, "downloads": []})),
        ("list_my_lists", json!({"lists": []})),
    ] {
        assert_eq!(read(&mut tui, name, json!({})), expected, "{name}");
    }
}

// Changing tools (FR-18, FR-19)

#[test]
fn ac_15_play_of_a_downloaded_item_starts_at_once() {
    let mut tui = Tui::with_library(library());

    let actions = done(&mut tui, "play", json!({"item": E1}));

    assert_eq!(actions, [play_command(0, "e1.mp3")]);
    assert_eq!(tui.row(22), playing_e1());
    // Like Enter on the loaded item.
    assert_eq!(done(&mut tui, "play", json!({"item": E1})), []);
}

#[test]
fn ac_15_play_of_another_item_downloads_it_first() {
    let mut tui = Tui::with_library(library());

    let actions = started(&mut tui, "play", json!({"item": E2}));
    assert_eq!(actions, [download(0, "e2")]);

    let actions = tui.send(finished(0, Ok("e2.mp3")));
    assert_eq!(actions[0], play_command(0, "e2.mp3"));
    assert_eq!(tui.find(22, "▶ E2"), 3);
}

/// Ends the playback 0 of `E1`.
fn end_e1(tui: &mut Tui) -> Vec<Action> {
    tui.send(Event::Playback(PlaybackEvent::Ended {
        id: 0,
        time: TIME.parse().unwrap(),
    }))
}

#[test]
fn ac_16_list_of_the_call_goes_on() {
    let mut tui = Tui::with_library(library());
    let arguments = json!({"item": E1, "list": "L1"});
    assert_eq!(
        done(&mut tui, "play", arguments),
        [play_command(0, "e1.mp3")]
    );

    // `E2` is not downloaded, so it plays after its download.
    assert_eq!(end_e1(&mut tui)[0], download(0, "e2"));
    let actions = tui.send(finished(0, Ok("e2.mp3")));
    assert_eq!(actions[0], play_command(1, "e2.mp3"));
}

#[test]
fn ac_16_without_a_list_nothing_is_next() {
    let mut tui = Tui::with_library(library());
    done(&mut tui, "play", json!({"item": E1}));

    let actions = end_e1(&mut tui);

    assert!(
        matches!(actions[..], [Action::SaveLibrary(_)]),
        "{actions:?}"
    );
}

#[test]
fn ac_17_pause_and_resume_are_sent_once() {
    let mut tui = Tui::with_library(library());
    done(&mut tui, "play", json!({"item": E1}));

    for (name, command) in [
        ("pause", PlaybackCommand::Pause),
        ("resume", PlaybackCommand::Resume),
    ] {
        let actions = done(&mut tui, name, json!({}));
        assert_eq!(actions, [Action::Playback(command)], "{name}");
        assert_eq!(done(&mut tui, name, json!({})), [], "{name}");
    }
}

#[test]
fn ac_17_seek_goes_to_the_position() {
    let mut tui = Tui::with_library(library());
    done(&mut tui, "play", json!({"item": E1}));
    tui.send(progress(0, 5, Some(600)));

    let actions = done(&mut tui, "seek", json!({"position": 120}));

    assert_eq!(actions, [Action::Playback(PlaybackCommand::Seek(120))]);
    let bar = format!("{}{}", "━".repeat(4), "─".repeat(16));
    let right = format!("{bar}  2:00 / 10:00  1.0x  Vol 100%");
    assert_eq!(tui.row(22), player_row("▶ E1", &right));
}

#[test]
fn ac_17_volume_mute_and_speed() {
    let mut tui = Tui::with_library(library());
    done(&mut tui, "play", json!({"item": E1}));
    // Calls the tool, which must send `command` and save, and checks the end of the player row.
    let mut check = |name: &str, arguments: Value, command: PlaybackCommand, shown: &str| {
        let actions = done(&mut tui, name, arguments);
        assert_eq!(actions.len(), 2, "{actions:?}");
        assert_eq!(actions[0], Action::Playback(command));
        saved(&actions);
        let right = format!("{}  0:00 / --:--  {shown}", "─".repeat(20));
        assert_eq!(tui.row(22), player_row("▶ E1", &right));
    };

    let muted = json!({"muted": true});
    check(
        "set_muted",
        muted,
        PlaybackCommand::SetVolume(0),
        "1.0x  Mute",
    );
    let volume = json!({"volume": 45});
    check(
        "set_volume",
        volume,
        PlaybackCommand::SetVolume(45),
        "1.0x  Vol 45%",
    );
    let speed = json!({"speed": 1.3});
    check(
        "set_speed",
        speed,
        PlaybackCommand::SetSpeed(13),
        "1.3x  Vol 45%",
    );

    assert_eq!(done(&mut tui, "set_muted", json!({"muted": false})), []);
}

/// The limits are allowed, also without a loaded item.
#[test]
fn fr_18_volume_and_speed_work_without_an_item() {
    let mut tui = Tui::with_library(library());
    for volume in [0, 5, 100] {
        let actions = done(&mut tui, "set_volume", json!({"volume": volume}));
        assert_eq!(json!(saved(&actions).player.volume), volume);
    }
    // 0.7 and 1.1 are not exact in binary.
    for (speed, tenths) in [(0.5, 5), (0.7, 7), (1.1, 11), (2.0, 20)] {
        let actions = done(&mut tui, "set_speed", json!({"speed": speed}));
        assert_eq!(saved(&actions).player.speed, tenths);
    }
    // A whole number in JSON.
    let actions = done(&mut tui, "set_speed", json!({"speed": 1}));
    assert_eq!(saved(&actions).player.speed, 10);
}

#[test]
fn ac_18_add_podcast_loads_the_feed() {
    let mut tui = Tui::with_library(library());
    let url = "https://new.example/rss";

    let actions = started(&mut tui, "add_podcast", json!({"url": url}));

    assert_eq!(actions, [Action::LoadFeed(url.to_owned())]);
    assert_eq!(tui.row(24), format!(" Loading {url}"));
}

#[test]
fn ac_18_add_tracks_loads_the_titles_and_downloads_them() {
    let mut tui = Tui::with_library(library());
    let url = "https://music.youtube.com/watch?v=t3";

    let actions = started(&mut tui, "add_tracks", json!({"url": url}));

    let load = Action::LoadTracks {
        url: url.to_owned(),
        source: TrackSource::Track("t3".to_owned()),
    };
    assert_eq!(actions, [load]);
    assert_eq!(tui.row(24), format!(" Loading {url}"));
    let actions = tui.send(Event::TracksLoaded {
        url: url.to_owned(),
        result: Ok(vec![track(3)]),
    });
    let track = "t3".to_owned();
    assert_eq!(actions[0], Action::DownloadTrack { id: 0, track });
}

#[test]
fn ac_18_download_starts_the_download() {
    let mut tui = Tui::with_library(library());

    let actions = started(&mut tui, "download", json!({"item": E2}));
    assert_eq!(actions, [download(0, "e2")]);

    // Like the key on a downloaded item.
    assert_eq!(done(&mut tui, "download", json!({"item": E1})), []);
}

#[test]
fn ac_18_check_updates_checks_every_feed() {
    let mut tui = Tui::with_library(library());

    let actions = started(&mut tui, "check_updates", json!({}));

    let check = |(id, url): (u64, &str)| Action::CheckFeed {
        id,
        url: url.to_owned(),
    };
    assert_eq!(actions, [(0, P1), (1, P2), (2, P3)].map(check));
    assert_eq!(tui.row(24), " Checking for updates");
}

#[test]
fn ac_19_lists_are_created_renamed_and_filled() {
    let mut tui = Tui::with_library(library());
    keys(&mut tui, "2");

    let actions = done(&mut tui, "create_list", json!({"name": "New"}));
    assert_eq!(saved(&actions).lists[2], list("New", &[]));
    assert_eq!(tui.row(5), list_row("New", "0"));

    let arguments = json!({"name": "New", "new_name": "Mix"});
    let actions = done(&mut tui, "rename_list", arguments);
    assert_eq!(saved(&actions).lists[2], list("Mix", &[]));

    let arguments = json!({"list": "Mix", "item": T1});
    let actions = done(&mut tui, "add_to_list", arguments);
    let t1 = ItemKey::Track {
        track: "t1".to_owned(),
    };
    assert_eq!(saved(&actions).lists[2], list("Mix", &[t1]));
    assert_eq!(tui.row(5), list_row("Mix", "1"));
    assert_eq!(tui.row(24), " Added to Mix");
}

#[test]
fn ac_19_moving_changes_the_order() {
    let mut tui = Tui::with_library(library());

    let arguments = json!({"list": "L1", "item": E2, "position": 1});
    let actions = done(&mut tui, "move_in_list", arguments);

    assert_eq!(actions.len(), 1);
    assert_eq!(saved(&actions).lists[0], list("L1", &[e2(), e1()]));
}

/// `J` moves the item step by step, so the others keep their order.
#[test]
fn ac_19_moving_over_several_places_keeps_the_other_items_in_order() {
    let (a, b, c) = (e1(), e2(), episode_key(P2, "e3"));
    let mut tui = Tui::with_library(Library {
        lists: vec![list("L", &[a.clone(), b.clone(), c.clone()])],
        ..unlisted()
    });

    let arguments = json!({"list": "L", "item": E1, "position": 3});
    let actions = done(&mut tui, "move_in_list", arguments);

    assert_eq!(actions.len(), 1);
    assert_eq!(saved(&actions).lists[0], list("L", &[b, c, a]));
}

#[test]
fn ac_20_removed_podcast_stops_and_loses_its_files() {
    let mut tui = Tui::with_library(unlisted());
    done(&mut tui, "play", json!({"item": E1}));

    let actions = done(&mut tui, "remove_podcast", json!({"podcast": P1}));

    let delete = Action::DeleteFile {
        title: "E1".to_owned(),
        file: "e1.mp3".to_owned(),
    };
    let stop = Action::Playback(PlaybackCommand::Stop);
    assert_eq!(actions[..actions.len() - 1], [stop, delete]);
    let podcasts = &saved(&actions).podcasts;
    assert_eq!(podcasts[..], unlisted().podcasts[1..]);
    assert_eq!(tui.row(24), " Removed: P1");
    assert_podcasts(&tui, &["P2", "P3"]);
}

#[test]
fn ac_20_listed_episode_of_a_removed_podcast_stays_playable() {
    let mut library = library();
    library.lists = vec![list("L1", &[e1()])];
    let mut tui = Tui::with_library(library);

    let actions = done(&mut tui, "remove_podcast", json!({"podcast": P1}));

    assert_eq!(actions.len(), 1, "{actions:?}");
    assert_eq!(saved(&actions).kept_podcasts[0].episodes[0].id, "e1");
    let arguments = json!({"item": E1, "list": "L1"});
    assert_eq!(
        done(&mut tui, "play", arguments),
        [play_command(0, "e1.mp3")]
    );
}

/// Checks that `pressed` and the tool do the same after the keys `before`: the same actions and
/// the same screen.
#[track_caller]
fn assert_same(before: &str, pressed: &str, name: &str, arguments: Value) {
    let mut by_keys = Tui::with_library(library());
    let mut by_tool = Tui::with_library(library());
    keys(&mut by_keys, before);
    keys(&mut by_tool, before);

    let expected = keys(&mut by_keys, pressed);
    let actions = done(&mut by_tool, name, arguments);

    assert_ne!(expected, [], "the keys do something");
    assert_eq!(actions, expected);
    assert_eq!(by_tool.rows(), by_keys.rows());
}

#[test]
fn ac_21_remove_track_does_the_same_as_the_keys() {
    assert_same("3", "xy", "remove_track", json!({"item": T1}));
}

#[test]
fn ac_21_remove_list_does_the_same_as_the_keys() {
    assert_same("2", "xy", "remove_list", json!({"name": "L1"}));
}

#[test]
fn ac_21_remove_from_list_does_the_same_as_the_keys() {
    let arguments = json!({"list": "L1", "item": E1});
    assert_same("2\n", "xy", "remove_from_list", arguments);
}

/// FR-18 for a tool that does not remove, with the selection of FR-22.
#[test]
fn fr_22_move_in_list_does_the_same_as_the_key() {
    let arguments = json!({"list": "L1", "item": E1, "position": 2});
    assert_same("2\n", "J", "move_in_list", arguments);
}

/// The last list that holds an item of a removed podcast takes its file with it.
#[test]
fn ac_21_last_list_of_a_kept_episode_deletes_its_file() {
    let mut tui = Tui::with_library(library());
    done(&mut tui, "remove_podcast", json!({"podcast": P1}));

    let actions = done(
        &mut tui,
        "remove_from_list",
        json!({"list": "L1", "item": E1}),
    );

    let delete = Action::DeleteFile {
        title: "E1".to_owned(),
        file: "e1.mp3".to_owned(),
    };
    assert_eq!(actions[0], delete);
    assert_eq!(saved(&actions).lists[0], list("L1", &[e2()]));
}

// Errors (FR-20)

/// Checks that the call fails with `line`, starts nothing and leaves the screen as it is.
#[track_caller]
fn assert_error(tui: &mut Tui, name: &str, arguments: Value, line: &str) {
    let before = tui.rows();
    let shown = format!("{name} {arguments}");
    let (answer, actions) = call(tui, name, arguments);
    assert_eq!(answer, Err(line.to_owned()), "{shown}");
    assert_eq!(actions, [], "{shown}");
    assert_eq!(tui.rows(), before, "{shown}");
}

#[test]
fn ac_22_unknown_names_are_errors() {
    let mut tui = Tui::with_library(library());
    // A message that must stay.
    keys(&mut tui, "r");
    let nowhere = "episode:https://a.example/rss e9";
    for (name, arguments, line) in [
        (
            "list_episodes",
            json!({"podcast": "https://x.example/"}),
            "Unknown podcast: https://x.example/",
        ),
        (
            "remove_podcast",
            json!({"podcast": "P1"}),
            "Unknown podcast: P1",
        ),
        (
            "play",
            json!({"item": nowhere}),
            "Unknown item: episode:https://a.example/rss e9",
        ),
        ("play", json!({"item": "E1"}), "Unknown item: E1"),
        ("play", json!({"item": ""}), "Unknown item: "),
        (
            "download",
            json!({"item": "track:t9"}),
            "Unknown item: track:t9",
        ),
        (
            "add_to_list",
            json!({"list": "L2", "item": "track:"}),
            "Unknown item: track:",
        ),
        (
            "remove_track",
            json!({"item": "track:t9"}),
            "Unknown track: track:t9",
        ),
        (
            "remove_track",
            json!({"item": E1}),
            "Unknown track: episode:https://a.example/rss e1",
        ),
        (
            "list_my_list_items",
            json!({"list": "L9"}),
            "Unknown list: L9",
        ),
        (
            "play",
            json!({"item": E1, "list": "L9"}),
            "Unknown list: L9",
        ),
        (
            "rename_list",
            json!({"name": "L9", "new_name": "A"}),
            "Unknown list: L9",
        ),
        (
            "add_to_list",
            json!({"list": "L9", "item": E1}),
            "Unknown list: L9",
        ),
        (
            "move_in_list",
            json!({"list": "L9", "item": E1, "position": 1}),
            "Unknown list: L9",
        ),
        (
            "remove_from_list",
            json!({"list": "L9", "item": E1}),
            "Unknown list: L9",
        ),
        ("remove_list", json!({"name": "L9"}), "Unknown list: L9"),
    ] {
        assert_error(&mut tui, name, arguments, line);
    }
}

#[test]
fn ac_22_item_that_is_not_in_the_list_is_an_error() {
    let mut tui = Tui::with_library(library());
    let line = "Not in L2: episode:https://a.example/rss e1";
    for name in ["play", "move_in_list", "remove_from_list"] {
        let mut arguments = json!({"list": "L2", "item": E1});
        if name == "move_in_list" {
            arguments["position"] = json!(1);
        }
        assert_error(&mut tui, name, arguments, line);
    }
}

#[test]
fn ac_22_player_tools_without_an_item_are_errors() {
    let mut tui = Tui::with_library(library());
    for (name, arguments) in [
        ("pause", json!({})),
        ("resume", json!({})),
        ("seek", json!({"position": 5})),
    ] {
        assert_error(&mut tui, name, arguments, "Nothing is playing");
    }
}

#[test]
fn ac_22_numbers_that_are_not_allowed_are_errors() {
    let mut tui = Tui::with_library(library());
    for volume in [json!(42), json!(101), json!(105), json!(-5)] {
        let line = "volume must be 0 to 100 in steps of 5";
        assert_error(&mut tui, "set_volume", json!({"volume": volume}), line);
    }
    for speed in [
        json!(0.4),
        json!(2.1),
        json!(1.25),
        json!(0),
        json!(-1.0),
        json!(1e300),
    ] {
        let line = "speed must be 0.5 to 2.0 in steps of 0.1";
        assert_error(&mut tui, "set_speed", json!({"speed": speed}), line);
    }
    for limit in [0, 201, -1] {
        let line = "limit must be 1 to 200";
        for name in ["list_tracks", "list_downloads"] {
            assert_error(&mut tui, name, json!({"limit": limit}), line);
        }
        let arguments = json!({"list": "L1", "limit": limit});
        assert_error(&mut tui, "list_my_list_items", arguments, line);
    }
    for position in [0, 3, -1] {
        let arguments = json!({"list": "L1", "item": E1, "position": position});
        assert_error(
            &mut tui,
            "move_in_list",
            arguments,
            "position must be 1 to 2",
        );
    }
}

#[test]
fn ac_22_empty_list_names_are_errors() {
    let mut tui = Tui::with_library(library());
    for name in ["", " \t"] {
        let line = "name must not be empty";
        assert_error(&mut tui, "create_list", json!({"name": name}), line);
        let arguments = json!({"name": "L1", "new_name": name});
        assert_error(&mut tui, "rename_list", arguments, line);
    }
}

#[test]
fn ac_22_check_without_a_podcast_is_an_error() {
    let mut tui = Tui::with_library(Library::default());
    assert_error(&mut tui, "check_updates", json!({}), "No podcasts yet");
}

/// The line is English in every language of the screen.
#[test]
fn ac_22_messages_of_the_keys_are_errors_in_english() {
    for language in ["en", "ja"] {
        let config = Config::parse(&format!("language = \"{language}\"")).unwrap();
        let mut tui = Tui::new(80, 24, config, library());
        for (name, arguments, line) in [
            (
                "add_podcast",
                json!({"url": "ftp://a.example/"}),
                "Invalid feed URL: ftp://a.example/",
            ),
            ("add_podcast", json!({"url": ""}), "Invalid feed URL: "),
            ("add_podcast", json!({"url": P1}), "Already subscribed: P1"),
            (
                "add_tracks",
                json!({"url": P1}),
                "Invalid YouTube URL: https://a.example/rss",
            ),
            (
                "create_list",
                json!({"name": "L2"}),
                "List already exists: L2",
            ),
            (
                "rename_list",
                json!({"name": "L1", "new_name": "L2"}),
                "List already exists: L2",
            ),
            (
                "add_to_list",
                json!({"list": "L1", "item": E1}),
                "Already in L1",
            ),
        ] {
            assert_error(&mut tui, name, arguments, line);
        }
    }
}

/// The spec gives no text for these, only that it is one line and that nothing happens (FR-12).
#[test]
fn fr_12_missing_and_wrongly_typed_arguments_are_errors() {
    let mut tui = Tui::with_library(library());
    for (name, arguments) in [
        ("play", json!({})),
        ("play", json!({"item": 1})),
        ("play", json!({"item": E1, "list": 1})),
        ("seek", json!({"position": "5"})),
        ("set_volume", json!({"volume": "45"})),
        ("set_muted", json!({"muted": "true"})),
        ("set_speed", json!({"speed": null})),
        ("list_tracks", json!({"offset": -1})),
        ("list_tracks", json!({"limit": "5"})),
        ("rename_list", json!({"name": "L1"})),
        ("remove_podcast", json!({"podcast": [P1]})),
    ] {
        let before = tui.rows();
        let shown = format!("{name} {arguments}");
        let (answer, actions) = call(&mut tui, name, arguments);
        assert_eq!(answer.unwrap_err().lines().count(), 1, "{shown}");
        assert_eq!(actions, [], "{shown}");
        assert_eq!(tui.rows(), before, "{shown}");
    }
}

// The screen (FR-21 to FR-24)

#[test]
fn ac_23_selected_podcast_stays_selected() {
    let mut tui = Tui::with_library(library());
    keys(&mut tui, "j");
    assert_eq!(tui.selected_rows(), [4]);

    done(&mut tui, "remove_podcast", json!({"podcast": P1}));

    assert_podcasts(&tui, &["P2", "P3"]);
    assert_eq!(tui.selected_rows(), [3]);
}

#[test]
fn ac_23_open_podcast_that_is_removed_closes() {
    let mut tui = Tui::with_library(library());
    keys(&mut tui, "\n");
    assert_eq!(tui.row(2), panel_top("P1", 80));

    done(&mut tui, "remove_podcast", json!({"podcast": P1}));

    assert_podcasts(&tui, &["P2", "P3"]);
    assert_eq!(tui.selected_rows(), [3]);
}

#[test]
fn fr_22_other_open_podcast_stays_open() {
    let mut tui = Tui::with_library(library());
    keys(&mut tui, "j\n");
    let before = tui.rows();

    done(&mut tui, "remove_podcast", json!({"podcast": P1}));

    assert_eq!(tui.rows()[..23], before[..23]);
    assert_eq!(tui.row(2), panel_top("P2", 80));
}

/// The rule after `x`: the last row when the last item is gone.
#[test]
fn fr_22_removed_last_podcast_leaves_the_one_before_it_selected() {
    let mut tui = Tui::with_library(library());
    keys(&mut tui, "jj");

    done(&mut tui, "remove_podcast", json!({"podcast": P3}));

    assert_eq!(tui.selected_rows(), [4]);
    assert_eq!(tui.row(4), list_row("P2", "1"));
}

#[test]
fn fr_22_selected_list_and_track_stay_selected() {
    let mut tui = Tui::with_library(library());
    keys(&mut tui, "2j3j2");

    done(&mut tui, "create_list", json!({"name": "New"}));
    assert_eq!(tui.selected_rows(), [4]);
    done(&mut tui, "remove_list", json!({"name": "L1"}));
    assert_eq!(tui.selected_rows(), [3]);
    assert_eq!(tui.row(3), list_row("L2", "0"));

    done(&mut tui, "remove_track", json!({"item": T1}));
    keys(&mut tui, "3");
    assert_eq!(tui.selected_rows(), [3]);
    assert_eq!(tui.row(3), track_row("T2", ""));
}

#[test]
fn fr_22_open_list_follows_its_item_and_closes_when_it_is_removed() {
    let mut tui = Tui::with_library(library());
    keys(&mut tui, "2\nj");

    done(
        &mut tui,
        "remove_from_list",
        json!({"list": "L1", "item": E1}),
    );
    assert_eq!(tui.row(2), panel_top("L1", 80));
    assert_eq!(tui.row(3), list_row("E2", ""));
    assert_eq!(tui.selected_rows(), [3]);

    done(&mut tui, "remove_list", json!({"name": "L1"}));
    assert_eq!(tui.row(2), panel_top("My Lists", 80));
    assert_eq!(tui.row(3), list_row("L2", "0"));
}

#[test]
fn fr_22_selected_download_stays_selected() {
    let mut tui = Tui::with_library(library());
    keys(&mut tui, "4");
    assert_eq!(tui.selected_rows(), [3]);
    let selected = tui.row(3);

    started(&mut tui, "download", json!({"item": E2}));

    assert_eq!(tui.selected_rows(), [4]);
    assert_eq!(tui.row(4), selected);
}

#[test]
fn ac_24_open_confirmation_closes() {
    let mut tui = Tui::with_library(library());
    keys(&mut tui, "jx");
    assert_dialog(&tui, "Remove podcast", "Remove \"P2\"?", "y: Yes  n: No");

    // An error changes nothing, so the dialog stays.
    let arguments = json!({"podcast": "P1"});
    assert_error(&mut tui, "remove_podcast", arguments, "Unknown podcast: P1");
    done(&mut tui, "remove_podcast", json!({"podcast": P1}));

    assert_no_dialog(&tui);
    assert_eq!(keys(&mut tui, "y"), []);
    assert_podcasts(&tui, &["P2", "P3"]);
}

#[test]
fn ac_24_add_podcast_input_stays_open() {
    let mut tui = Tui::with_library(library());
    keys(&mut tui, "aab");

    done(&mut tui, "remove_podcast", json!({"podcast": P1}));

    assert_dialog(&tui, "Add podcast", "ab", INPUT_KEYS);
}

#[test]
fn fr_23_rename_list_and_add_to_list_dialogs_close() {
    for before in ["2e", "1\np"] {
        let mut tui = Tui::with_library(library());
        keys(&mut tui, before);
        assert_ne!(tui.row(11), panel_row("", 80), "{before}");

        done(&mut tui, "create_list", json!({"name": "New"}));

        assert_no_dialog(&tui);
    }
}

#[test]
fn fr_23_renaming_closes_the_question_about_a_list() {
    let mut tui = Tui::with_library(library());
    keys(&mut tui, "2x");

    let arguments = json!({"name": "L1", "new_name": "Mix"});
    done(&mut tui, "rename_list", arguments);

    assert_no_dialog(&tui);
    assert_eq!(keys(&mut tui, "y"), []);
}

#[test]
fn fr_23_help_and_new_list_input_stay_open() {
    let mut tui = Tui::with_library(library());
    tui.send(key('?'));
    done(&mut tui, "remove_list", json!({"name": "L2"}));
    assert_eq!(columns(&tui, 1, 16, 65), panel_top("Help", 50));
    tui.send(press(KeyCode::Esc));

    keys(&mut tui, "2aab");
    done(&mut tui, "remove_list", json!({"name": "L1"}));
    assert_dialog(&tui, "New list", "ab", INPUT_KEYS);
}

/// The description is about an episode, and no key in it changes something.
#[test]
fn fr_23_episode_description_stays_open() {
    let mut tui = Tui::with_library(library());
    tui.send(press(KeyCode::Enter));
    tui.send(key('i'));

    done(&mut tui, "remove_list", json!({"name": "L2"}));

    assert_eq!(columns(&tui, 4, 3, 78), panel_top("E1", 76));
}

/// The matches follow the change (list-search FR-13), and `Enter` selects what is shown.
#[test]
fn fr_23_search_stays_open() {
    let mut tui = Tui::with_library(library());
    keys(&mut tui, "/P3");

    done(&mut tui, "remove_podcast", json!({"podcast": P1}));

    assert_eq!(columns(&tui, 4, 3, 78), panel_top("Search", 76));
    assert_eq!(columns(&tui, 5, 5, 8), "/P3 ");
    assert_eq!(columns(&tui, 6, 7, 9), "P3 ");
    tui.send(press(KeyCode::Enter));
    assert_no_dialog(&tui);
    keys(&mut tui, "x");
    assert_dialog(&tui, "Remove podcast", "Remove \"P3\"?", "y: Yes  n: No");
}

#[test]
fn ac_25_tab_stays_and_the_player_shows_the_item() {
    let mut tui = Tui::with_library(library());
    tui.send(key('5'));

    done(&mut tui, "play", json!({"item": E1}));

    assert_eq!(tui.row(2), panel_top("About", 80));
    assert_eq!(tui.row(22), playing_e1());
}

#[test]
fn ac_25_tools_work_in_a_small_terminal() {
    let mut tui = Tui::new(60, 20, Config::default(), library());

    let actions = done(&mut tui, "play", json!({"item": E1}));

    assert_eq!(actions, [play_command(0, "e1.mp3")]);
    assert_eq!(tui.row(1), "Terminal too small: 60x20 (need 80x24)");
    tui.resize(80, 24);
    assert_eq!(tui.row(22), playing_e1());
}
