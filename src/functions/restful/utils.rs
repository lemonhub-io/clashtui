use super::*;
use crate::config::CoreType;

macro_rules! timeout {
    () => {
        CONFIG.cfg_file.timeout.unwrap_or(DEFAULT_TIMEOUT)
    };
}

pub fn request(
    method: minreq::Method,
    sub_url: &str,
    payload: Option<String>,
) -> Result<minreq::Response> {
    request_for_core(CONFIG.core_type(), method, sub_url, payload)
}

pub fn request_for_core(
    core: CoreType,
    method: minreq::Method,
    sub_url: &str,
    payload: Option<String>,
) -> Result<minreq::Response> {
    let controller = CONFIG.controller_for_core(core);
    let address =
        url::Url::parse(controller).map_err(|_| http_error("Invalid core controller URL"))?;
    let is_local = match address.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        Some(url::Host::Domain(domain)) => domain == "localhost",
        None => false,
    };
    if !is_local {
        return Err(http_error("The controller must listen on loopback"));
    }
    let mut req = minreq::Request::new(
        method,
        format!("{}{sub_url}", controller.trim_end_matches('/')),
    )
    .with_max_redirects(0);
    if let Some(kv) = payload {
        req = req
            .with_header("Content-Type", "application/json")
            .with_body(kv);
    }
    if let Some(secret) = CONFIG.secret_for_core(core) {
        req = req.with_header(headers::AUTHORIZATION, format!("Bearer {secret}"));
    }
    let response = req.with_timeout(timeout!()).send()?;
    if !(200..300).contains(&response.status_code) {
        return Err(http_error(format!(
            "Core API returned HTTP {}",
            response.status_code
        )));
    }
    Ok(response)
}

fn http_error(message: impl Into<String>) -> minreq::Error {
    minreq::Error::IoError(std::io::Error::other(message.into()))
}
