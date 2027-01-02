//! Testing a video address the way a player uses it, step by step, so that a camera fault can
//! be told from a fault in the program that shows the picture.
use crate::http::{Login, authorize, broken, slow};
use c4_ctx::{AreaError, AreaResult};
use serde::Serialize;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Track {
    /// `video`, `audio`, `application`.
    pub media: String,
    pub codec: String,
    pub packets: usize,
    pub kbit: f32,
    #[serde(skip)]
    pub control: String,
    /// The number of its packets, and what its decoder has to know before the first one.
    #[serde(skip)]
    pub payload: Option<u8>,
    #[serde(skip)]
    pub format: String,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct Test {
    pub url: String,
    /// `connect`, `answer`, `sign_in`, `describe`, `play`, `picture`: how far it came.
    pub reached: &'static str,
    pub ok: bool,
    /// What it means, in one sentence.
    pub verdict: String,
    pub server: String,
    pub tracks: Vec<Track>,
    /// Frames a second, counted.
    pub fps: f32,
    pub first_picture_ms: Option<f32>,
}

/// `rtsp://host:554/path` in parts. A sign-in inside the address is refused.
pub fn parse(url: &str) -> AreaResult<(String, u16)> {
    let bad = || AreaError::bad_request("A video address looks like rtsp://192.168.1.20:554/stream1.");
    let rest = url.trim().strip_prefix("rtsp://").ok_or_else(bad)?;
    let host = rest.split(['/', '?']).next().unwrap_or("");
    if host.contains('@') {
        return Err(AreaError::bad_request("Leave the name and password out of the address and fill in the sign-in instead."));
    }
    if host.is_empty() || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(bad());
    }
    match host.rsplit_once(':') {
        Some((h, p)) => Ok((h.into(), p.parse().map_err(|_| bad())?)),
        None => Ok((host.into(), 554)),
    }
}

/// One conversation about one video.
pub struct Session {
    s: TcpStream,
    buf: Vec<u8>,
    seq: u32,
    url: String,
    host: String,
    login: Option<Login>,
    asked: Vec<String>,
    /// Where the tracks are, once it was described.
    base: String,
    /// The name the camera gave this viewing, and how long it lives without a sign of life.
    id: String,
    pub lives: Duration,
    /// The camera knows this question; it serves as the sign of life.
    knows_get: bool,
}
pub struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}
impl Answer {
    fn get(&self, k: &str) -> &str {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map_or("", |(_, v)| v)
    }
    /// The ways to sign in that it takes.
    fn wants(&self) -> Vec<String> {
        self.headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case("www-authenticate")).map(|(_, v)| v.clone()).collect()
    }
}
/// What stands next in the stream.
pub enum Piece {
    Answer(Answer),
    /// Channel and data of one RTP packet.
    Data(u8, Vec<u8>),
}

impl Session {
    /// Connect and say hello. Gives the name of the server, too.
    pub async fn open(url: &str, login: Option<Login>) -> AreaResult<(Session, String)> {
        let mut s = Session::connect(url, login).await?;
        let server = s.hello().await?;
        Ok((s, server))
    }
    async fn connect(url: &str, login: Option<Login>) -> AreaResult<Session> {
        let (host, port) = parse(url)?;
        let s = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect((host.as_str(), port))).await.map_err(|_| slow(&host))?.map_err(|e| broken(&host, &e))?;
        Ok(Session { s, buf: vec![], seq: 0, url: url.trim().into(), host, login, asked: vec![], base: String::new(), id: String::new(), lives: Duration::from_secs(60), knows_get: false })
    }
    async fn hello(&mut self) -> AreaResult<String> {
        let a = self.ask("OPTIONS", &self.url.clone(), "").await?;
        self.knows_get = a.get("public").to_uppercase().contains("GET_PARAMETER");
        Ok(a.get("server").chars().take(80).collect())
    }
    /// The tracks it has.
    pub async fn describe(&mut self) -> AreaResult<Vec<Track>> {
        let a = self.ask("DESCRIBE", &self.url.clone(), "Accept: application/sdp\r\n").await?;
        match a.status {
            200 => {}
            401 | 403 if self.login.is_none() => return Err(crate::logins::needed(&self.host)),
            404 => return Err(AreaError::new(502, "not_found", "There is no video at this address on the camera.")),
            _ => return Err(self.no(&a)),
        }
        self.base = match a.get("content-base") {
            "" => self.url.clone(),
            b => b.to_string(),
        };
        Ok(tracks(&a.body))
    }
    /// Take a track along. Gives the channel of its packets: `n * 2`, unless the camera wants another one.
    pub async fn take(&mut self, t: &Track, n: usize) -> AreaResult<u8> {
        let to = match t.control.as_str() {
            c if c.starts_with("rtsp://") => c.to_string(),
            "" | "*" => self.base.clone(),
            c => format!("{}/{c}", self.base.trim_end_matches('/')),
        };
        // Its own address may be written with another host; the sign-in only goes to this one.
        let extra = if self.id.is_empty() { String::new() } else { format!("Session: {}\r\n", self.id) };
        let a = self.ask("SETUP", &to, &format!("Transport: RTP/AVP/TCP;unicast;interleaved={}-{}\r\n{extra}", n * 2, n * 2 + 1)).await?;
        if a.status != 200 {
            return Err(self.no(&a));
        }
        let mut said = a.get("session").split(';').map(str::trim);
        self.id = said.next().unwrap_or("").to_string();
        if let Some(s) = said.find_map(|p| p.strip_prefix("timeout=")?.parse().ok()) {
            self.lives = Duration::from_secs(s);
        }
        let channel = a.get("transport").split(';').find_map(|p| p.trim().strip_prefix("interleaved=")?.split('-').next()?.parse().ok());
        Ok(channel.unwrap_or(n as u8 * 2))
    }
    pub async fn play(&mut self) -> AreaResult<()> {
        let a = self.ask("PLAY", &self.base.clone(), &format!("Session: {}\r\nRange: npt=0.000-\r\n", self.id)).await?;
        if a.status == 200 { Ok(()) } else { Err(self.no(&a)) }
    }
    /// Still here. The answer comes between the pictures, see [`heard`](Self::heard).
    pub async fn alive(&mut self) -> AreaResult<()> {
        let (how, more) = (if self.knows_get { "GET_PARAMETER" } else { "OPTIONS" }, format!("Session: {}\r\n", self.id));
        self.say(how, &self.base.clone(), &more).await.map(|_| ())
    }
    /// The answer to a sign of life: the camera may want the next question signed with another number.
    pub fn heard(&mut self, a: &Answer) {
        if a.status == 401 {
            self.asked = a.wants();
        }
    }
    /// The end of it. Nobody waits long for the answer.
    pub async fn end(&mut self) {
        let more = format!("Session: {}\r\n", self.id);
        let _ = tokio::time::timeout(Duration::from_millis(500), self.ask("TEARDOWN", &self.base.clone(), &more)).await;
    }
    /// What an answer other than yes means.
    fn no(&self, a: &Answer) -> AreaError {
        match a.status {
            401 | 403 if self.login.is_some() => crate::logins::refused(&self.host),
            401 | 403 => crate::logins::needed(&self.host),
            453 | 503 => AreaError::new(502, "too_many", "The camera has no room for one more viewer now."),
            s => AreaError::new(502, "refused", format!("It answered with error {s}.")),
        }
    }

    fn cut(&mut self) -> Option<Piece> {
        if self.buf.first() == Some(&b'$') {
            let n = u16::from_be_bytes([*self.buf.get(2)?, *self.buf.get(3)?]) as usize;
            if self.buf.len() < 4 + n {
                return None;
            }
            let p: Vec<u8> = self.buf.drain(..4 + n).collect();
            return Some(Piece::Data(p[1], p[4..].to_vec()));
        }
        let end = self.buf.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
        let head = String::from_utf8_lossy(&self.buf[..end]).into_owned();
        let mut l = head.lines();
        let status = l.next()?.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
        let headers: Vec<(String, String)> = l.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().into(), v.trim().into())).collect();
        let n = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.parse().ok()).unwrap_or(0usize).min(1 << 20);
        if self.buf.len() < end + n {
            return None;
        }
        let body = String::from_utf8_lossy(&self.buf[end..end + n]).into_owned();
        self.buf.drain(..end + n);
        Some(Piece::Answer(Answer { status, headers, body }))
    }
    /// Can be given up halfway: what came so far is not lost.
    pub async fn next(&mut self) -> AreaResult<Piece> {
        loop {
            if let Some(p) = self.cut() {
                return Ok(p);
            }
            if self.buf.len() > 8 << 20 {
                return Err(AreaError::new(502, "bad_reply", format!("{} sent something that is not RTSP.", self.host)));
            }
            let n = self.s.read_buf(&mut self.buf).await.map_err(|e| broken(&self.host, &e))?;
            if n == 0 {
                return Err(broken(&self.host, &std::io::ErrorKind::UnexpectedEof.into()));
            }
        }
    }
    /// Send a question. True: a sign-in went with it.
    async fn say(&mut self, method: &str, url: &str, more: &str) -> AreaResult<bool> {
        self.seq += 1;
        let signed = self.login.as_ref().filter(|_| !self.asked.is_empty()).and_then(|l| authorize(&self.asked.iter().map(String::as_str).collect::<Vec<_>>(), l, method, url));
        let auth = signed.as_ref().map_or(String::new(), |a| format!("Authorization: {a}\r\n"));
        let q = format!("{method} {url} RTSP/1.0\r\nCSeq: {}\r\nUser-Agent: network tools\r\n{auth}{more}\r\n", self.seq);
        self.s.write_all(q.as_bytes()).await.map_err(|e| broken(&self.host, &e))?;
        Ok(signed.is_some())
    }
    async fn ask(&mut self, method: &str, url: &str, more: &str) -> AreaResult<Answer> {
        let mut late = false;
        for _ in 0..3 {
            let signed = self.say(method, url, more).await?;
            let a = tokio::time::timeout(Duration::from_secs(6), async {
                loop {
                    if let Piece::Answer(a) = self.next().await? {
                        return AreaResult::Ok(a);
                    }
                }
            })
            .await
            .map_err(|_| slow(&self.host))??;
            if a.status == 401 && self.login.is_some() {
                let wants = a.wants();
                // "Stale" says that only the number was too old, not that the password is wrong.
                let old = signed && !late && wants.iter().any(|w| w.to_lowercase().replace('"', "").contains("stale=true"));
                if !signed || old {
                    (self.asked, late) = (wants, old);
                    continue;
                }
            }
            return Ok(a);
        }
        Err(crate::logins::refused(&self.host))
    }
}

/// The tracks of a session description.
fn tracks(sdp: &str) -> Vec<Track> {
    let mut out: Vec<Track> = vec![];
    for l in sdp.lines().map(str::trim) {
        if let Some(m) = l.strip_prefix("m=") {
            let mut w = m.split_whitespace();
            let media = w.next().unwrap_or("").to_string();
            let number = w.nth(2);
            let codec = match number {
                Some("0") => "PCMU",
                Some("8") => "PCMA",
                Some("26") => "MJPEG",
                _ => "",
            };
            out.push(Track { media, codec: codec.into(), payload: number.and_then(|n| n.parse().ok()), ..Default::default() });
        } else if let Some(t) = out.last_mut() {
            // A track can offer several kinds: the first one is what comes.
            let mine = |r: &str| t.payload.is_none() || r.split_whitespace().next().and_then(|n| n.parse().ok()) == t.payload;
            if let Some(r) = l.strip_prefix("a=rtpmap:").filter(|r| mine(r)) {
                t.codec = r.split_whitespace().nth(1).and_then(|c| c.split('/').next()).unwrap_or("").to_uppercase();
            } else if let Some(f) = l.strip_prefix("a=fmtp:").filter(|r| mine(r)) {
                t.format = f.split_once(' ').map_or("", |f| f.1).into();
            } else if let Some(c) = l.strip_prefix("a=control:") {
                t.control = c.into();
            }
        }
    }
    out
}

/// Go through all the steps and watch the picture data for `watch`.
pub async fn test(url: &str, login: Option<&Login>, watch: Duration) -> AreaResult<Test> {
    let (host, port) = parse(url)?;
    let mut t = Test { url: url.trim().into(), reached: "connect", ..Default::default() };
    let r = steps(&mut t, login, watch).await;
    if let Err(e) = r {
        t.verdict = match (t.reached, e.code.as_str()) {
            ("connect", "nothing_listens") => format!("{host} is there, but its video service is off or on another port."),
            ("connect", _) => format!("{host} cannot be reached on port {port}. Check its power, its cable and its address."),
            (_, "sign_in_needed" | "sign_in_refused") => e.message,
            ("answer" | "sign_in", _) => format!("The camera answers, but the video address is not right. {}", e.message),
            ("describe", _) => format!("The camera describes its video but does not start it. It may have too many viewers. {}", e.message),
            _ => format!("The camera started the video but sends no picture. That is a fault of the camera. {}", e.message),
        };
    }
    Ok(t)
}

async fn steps(t: &mut Test, login: Option<&Login>, watch: Duration) -> AreaResult<()> {
    let mut s = Session::connect(&t.url, login.cloned()).await?;
    t.server = s.hello().await?;
    t.reached = "answer";
    t.tracks = s.describe().await?;
    t.reached = "describe";
    for (i, tr) in t.tracks.iter().enumerate() {
        s.take(tr, i).await?;
    }
    s.play().await?;
    t.reached = "play";
    let start = Instant::now();
    let video = t.tracks.iter().position(|t| t.media == "video").unwrap_or(0) as u8 * 2;
    let mut bytes: BTreeMap<u8, (usize, usize)> = BTreeMap::new();
    let mut stamps = std::collections::BTreeSet::new();
    while start.elapsed() < watch {
        let Ok(p) = tokio::time::timeout(watch - start.elapsed(), s.next()).await else { break };
        if let Piece::Data(ch, d) = p? {
            let b = bytes.entry(ch).or_default();
            *b = (b.0 + 1, b.1 + d.len());
            if ch == video && d.len() >= 12 {
                t.first_picture_ms.get_or_insert(start.elapsed().as_secs_f32() * 1000.0);
                stamps.insert([d[4], d[5], d[6], d[7]]);
            }
        }
    }
    s.end().await;
    let secs = start.elapsed().as_secs_f32().max(0.1);
    for (i, tr) in t.tracks.iter_mut().enumerate() {
        let (n, b) = bytes.get(&(i as u8 * 2)).copied().unwrap_or_default();
        (tr.packets, tr.kbit) = (n, b as f32 * 8.0 / 1000.0 / secs);
    }
    t.fps = stamps.len() as f32 / secs;
    if stamps.is_empty() {
        return Err(AreaError::new(502, "no_picture", format!("Nothing came in {:.0} seconds.", secs)));
    }
    t.reached = "picture";
    t.ok = true;
    t.verdict = "The camera and its video address work. If a picture is missing somewhere else, the fault is there and not in the camera.".into();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_addresses_and_tracks() {
        assert_eq!(parse("rtsp://10.77.0.20/s1").unwrap(), ("10.77.0.20".into(), 554));
        assert!(!parse("rtsp://a:made-up@10.77.0.20/").unwrap_err().message.contains("made-up"));
        let t = tracks("v=0\r\nm=video 0 RTP/AVP 96\r\na=rtpmap:96 H264/90000\r\na=control:track1\r\nm=audio 0 RTP/AVP 0\r\na=control:track2\r\n");
        assert_eq!((t[0].codec.as_str(), t[0].control.as_str(), t[1].codec.as_str()), ("H264", "track1", "PCMU"));
        let t = tracks("m=video 0 RTP/AVP 96 97\r\na=rtpmap:96 H264/90000\r\na=fmtp:96 packetization-mode=1;sprop-parameter-sets=Z0I=,aM4=\r\na=rtpmap:97 H265/90000\r\na=fmtp:97 x=1\r\n");
        assert_eq!((t[0].codec.as_str(), t[0].payload, t[0].format.as_str()), ("H264", Some(96), "packetization-mode=1;sprop-parameter-sets=Z0I=,aM4="));
    }
}
