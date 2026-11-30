//! DDC/CI spoken directly over a raw byte [`Transport`]: timing, retries
//! and reassembly of the capability string.

use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::backend::{Control, Transport};
use crate::proto::{self, VcpValue};
use crate::{Error, Result};

/// DDC/CI requires the host to leave the display alone for this long after
/// any message before sending the next or reading a reply.
const COMMAND_GAP: Duration = Duration::from_millis(50);
const ATTEMPTS: usize = 4;
/// Capability strings are a few hundred bytes; this only stops a runaway.
const MAX_CAPS_LEN: usize = 8192;

pub struct RawDdc<T: Transport> {
    transport: T,
    last_command: Option<Instant>,
}

impl<T: Transport> RawDdc<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            last_command: None,
        }
    }
}

impl<T: Transport> Control for RawDdc<T> {
    fn get_vcp(&mut self, code: u8) -> Result<VcpValue> {
        let request = proto::get_vcp_request(code);
        self.retry(|d| {
            let mut reply = [0u8; proto::VCP_REPLY_LEN];
            d.exchange(&request, &mut reply)?;
            proto::parse_vcp_reply(&reply, code)
        })
    }

    fn set_vcp(&mut self, code: u8, value: u16) -> Result<()> {
        let request = proto::set_vcp_request(code, value);
        self.retry(|d| d.send(&request))
    }

    fn capabilities_string(&mut self) -> Result<String> {
        let mut bytes = Vec::new();
        loop {
            let offset = bytes.len() as u16;
            let request = proto::caps_request(offset);
            let fragment = self.retry(|d| {
                let mut reply = [0u8; proto::CAPS_REPLY_LEN];
                d.exchange(&request, &mut reply)?;
                proto::parse_caps_reply(&reply, offset).map(<[u8]>::to_vec)
            })?;
            if fragment.is_empty() {
                break;
            }
            bytes.extend_from_slice(&fragment);
            if bytes.len() > MAX_CAPS_LEN {
                return Err(Error::Capabilities("capability string never ended"));
            }
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

impl<T: Transport> RawDdc<T> {
    fn send(&mut self, request: &[u8]) -> Result<()> {
        if let Some(last) = self.last_command {
            sleep(COMMAND_GAP.saturating_sub(last.elapsed()));
        }
        let result = self.transport.write(request);
        self.last_command = Some(Instant::now());
        result
    }

    fn exchange(&mut self, request: &[u8], reply: &mut [u8]) -> Result<()> {
        self.send(request)?;
        sleep(COMMAND_GAP);
        let result = self.transport.read(reply);
        self.last_command = Some(Instant::now());
        // Raw bytes, for diagnosing displays that bend the protocol.
        if std::env::var_os("OPENDM_TRACE").is_some() {
            eprintln!("ddc > {request:02X?}\nddc < {reply:02X?} {result:?}");
        }
        result
    }

    /// DDC/CI over a busy I2C bus drops and corrupts messages routinely, so
    /// transient failures are retried. A definite "unsupported" is not.
    fn retry<R>(&mut self, mut op: impl FnMut(&mut Self) -> Result<R>) -> Result<R> {
        let mut last = Error::Protocol("no attempts made");
        for _ in 0..ATTEMPTS {
            match op(self) {
                Ok(value) => return Ok(value),
                Err(e @ Error::UnsupportedFeature(_)) => return Err(e),
                Err(e) => last = e,
            }
        }
        Err(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::{Display, DisplayInfo};
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    /// Replays scripted replies and records what was written.
    #[derive(Default)]
    struct Script {
        replies: VecDeque<Vec<u8>>,
        written: Vec<Vec<u8>>,
    }

    struct Fake(Arc<Mutex<Script>>);

    impl Transport for Fake {
        fn write(&mut self, data: &[u8]) -> Result<()> {
            self.0.lock().unwrap().written.push(data.to_vec());
            Ok(())
        }
        fn read(&mut self, buf: &mut [u8]) -> Result<()> {
            let reply = self
                .0
                .lock()
                .unwrap()
                .replies
                .pop_front()
                .unwrap_or_default();
            buf.fill(0);
            buf[..reply.len()].copy_from_slice(&reply);
            Ok(())
        }
    }

    fn reply(payload: &[u8]) -> Vec<u8> {
        let mut raw = vec![0x6E, 0x80 | payload.len() as u8];
        raw.extend_from_slice(payload);
        raw.push(raw.iter().fold(0x50, |acc, b| acc ^ b));
        raw
    }

    fn display(replies: Vec<Vec<u8>>) -> (Display, Arc<Mutex<Script>>) {
        let script = Arc::new(Mutex::new(Script {
            replies: replies.into(),
            ..Default::default()
        }));
        let info = DisplayInfo {
            id: "t".into(),
            name: "Test".into(),
            manufacturer: None,
            serial: None,
        };
        (Display::from_transport(info, Fake(script.clone())), script)
    }

    #[test]
    fn get_retries_past_a_corrupt_reply() {
        let good = reply(&[0x02, 0x00, 0x10, 0x00, 0x00, 0x64, 0x00, 0x32]);
        let (mut d, script) = display(vec![vec![0x6E, 0x88, 0xDE, 0xAD], good]);
        assert_eq!(
            d.get_vcp(0x10).unwrap(),
            VcpValue {
                current: 50,
                max: 100
            }
        );
        assert_eq!(script.lock().unwrap().written.len(), 2);
    }

    #[test]
    fn unsupported_feature_is_not_retried() {
        let unsupported = reply(&[0x02, 0x01, 0x62, 0x00, 0x00, 0x00, 0x00, 0x00]);
        let (mut d, script) = display(vec![unsupported]);
        assert!(matches!(
            d.get_vcp(0x62),
            Err(Error::UnsupportedFeature(0x62))
        ));
        assert_eq!(script.lock().unwrap().written.len(), 1);
    }

    #[test]
    fn gives_up_on_a_silent_display() {
        let (mut d, script) = display(vec![]);
        assert!(matches!(d.get_vcp(0x10), Err(Error::Protocol(_))));
        assert_eq!(script.lock().unwrap().written.len(), ATTEMPTS);
    }

    #[test]
    fn capabilities_are_assembled_from_fragments() {
        let text = b"(model(T1)vcp(10 60(0F 11)))";
        let (a, b) = text.split_at(16);
        let frag = |offset: u16, data: &[u8]| {
            let mut p = vec![0xE3, (offset >> 8) as u8, offset as u8];
            p.extend_from_slice(data);
            reply(&p)
        };
        let (mut d, script) = display(vec![frag(0, a), frag(16, b), frag(text.len() as u16, &[])]);
        let caps = d.capabilities().unwrap();
        assert_eq!(caps.model.as_deref(), Some("T1"));
        assert_eq!(caps.values(0x60), [0x0F, 0x11]);
        assert_eq!(script.lock().unwrap().written[1], proto::caps_request(16));
    }

    #[test]
    fn set_writes_the_framed_request() {
        let (mut d, script) = display(vec![]);
        d.set_vcp(0x10, 50).unwrap();
        assert_eq!(
            script.lock().unwrap().written,
            [proto::set_vcp_request(0x10, 50)]
        );
    }
}
