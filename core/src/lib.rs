//! Oxidive core: plans with Gemini Live, finds each target through
//! Accessibility, checks it with a local safety gate, acts, and waits for the
//! screen to settle. The app shell drives it over JSON lines (`serve`).
pub mod between;
pub mod chrome;
#[cfg(unix)]
pub mod chrome_hold;
pub mod browser_lane;
pub mod cli_planner;
pub mod control_log;
pub mod decision;
pub mod desktop;
pub mod engine;
pub mod fake;
pub mod files;
pub mod flyer;
pub mod game;
pub mod guard;
pub mod http_planner;
pub mod responses_ws;
pub mod heard;
pub mod instant;
pub mod lean;
pub mod live;
pub mod mcp;
pub mod mcp_client;
pub mod platformer;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod nav;
pub mod notebook;
pub mod page_nav;
pub mod pay;
pub mod pointer;
pub mod protocol;
pub mod recent;
pub mod record;
pub mod running;
pub mod reflex;
pub mod runner;
pub mod redact;
pub mod safety;
pub mod settle;
pub mod tapper;
pub mod target;
pub mod vision;
pub mod voice;
pub mod watch;
