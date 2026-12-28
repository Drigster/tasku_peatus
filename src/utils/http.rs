//! The HTTP client every request of the app goes through, so that each one
//! says which app sent it, its version and where to find out more.

use std::sync::LazyLock;

use ureq::{Agent, RequestBuilder, typestate::WithoutBody};

/// Sent with every request, for example
/// `TaskuPeatus/0.10.0 (+https://github.com/Drigster/tasku_peatus)`.
pub const USER_AGENT: &str = concat!(
    "TaskuPeatus/",
    env!("CARGO_PKG_VERSION"),
    " (+",
    env!("CARGO_PKG_REPOSITORY"),
    ")"
);

/// One client for the whole app, which also lets requests to the same server
/// reuse a connection.
static AGENT: LazyLock<Agent> = LazyLock::new(|| {
    Agent::config_builder()
        .user_agent(USER_AGENT)
        .build()
        .into()
});

/// A GET request to `url`, sent with [`USER_AGENT`].
pub fn get(url: &str) -> RequestBuilder<WithoutBody> {
    AGENT.get(url)
}

/// A HEAD request to `url`, sent with [`USER_AGENT`].
pub fn head(url: &str) -> RequestBuilder<WithoutBody> {
    AGENT.head(url)
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };

    use super::*;

    #[test]
    fn the_user_agent_names_the_app_its_version_and_repository() {
        assert_eq!(
            USER_AGENT,
            format!(
                "TaskuPeatus/{} (+https://github.com/Drigster/tasku_peatus)",
                env!("CARGO_PKG_VERSION")
            )
        );
    }

    /// Answers one request on a local port and returns its User-Agent.
    fn user_agent_sent(send: impl FnOnce(&str)) -> Option<String> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut user_agent = None;
            for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                let line = line.unwrap();
                if line.is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(": ")
                    && name.eq_ignore_ascii_case("user-agent")
                {
                    user_agent = Some(value.to_string());
                }
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
            user_agent
        });
        send(&url);
        server.join().unwrap()
    }

    #[test]
    fn get_requests_send_the_user_agent() {
        let sent = user_agent_sent(|url| {
            get(url).call().unwrap();
        });
        assert_eq!(sent.as_deref(), Some(USER_AGENT));
    }

    #[test]
    fn head_requests_send_the_user_agent() {
        let sent = user_agent_sent(|url| {
            head(url).call().unwrap();
        });
        assert_eq!(sent.as_deref(), Some(USER_AGENT));
    }
}
