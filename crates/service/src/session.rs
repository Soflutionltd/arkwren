//! One client connection: the peer is checked once, then each frame is a
//! request answered by one reply. The service builds every plan itself from
//! rule ids it allows, and runs only a selection it issued a token for.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base::{AppState, EnvMap, ExecuteError, ExecuteOptions, Places, Plan, Rule, Settings};

use crate::peer::{PeerIdentity, PeerRefusal, Policy};
use crate::protocol::{
    Envelope, FrameError, ItemResult, MAX_RULES, PROTOCOL_VERSION, PlanItem, Refusal, Reply,
    Request, Response, read_frame, write_frame,
};

/// Requests one connection may send within [`RATE_WINDOW`].
pub const MAX_REQUESTS: usize = 30;
pub const RATE_WINDOW: Duration = Duration::from_secs(10);
/// Plans one connection may hold; the oldest is dropped.
pub const MAX_PLANS: usize = 4;

/// What the service works with. The rules are its whole scope: a request
/// naming any other rule is refused.
pub struct Service {
    pub rules: Vec<Rule>,
    pub env: EnvMap,
    pub home: String,
    pub places: Places,
    pub settings: Settings,
    pub policy: Policy,
    /// The administrator tasks it may run, by id. Any other is refused.
    pub tasks: Vec<String>,
}

pub struct Session<'a> {
    service: &'a Service,
    plans: VecDeque<(String, Plan)>,
    recent: VecDeque<SystemTime>,
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

fn refused(reason: Refusal, message: &str) -> Response {
    Response::Refused {
        reason,
        message: message.to_string(),
    }
}

impl<'a> Session<'a> {
    /// Opens a session only for a peer the policy accepts.
    pub fn open(service: &'a Service, peer: &PeerIdentity) -> Result<Self, PeerRefusal> {
        service.policy.check(peer)?;
        Ok(Self {
            service,
            plans: VecDeque::new(),
            recent: VecDeque::new(),
        })
    }

    /// Answers one frame. Never panics on what a client sends.
    pub fn handle(&mut self, frame: &[u8], now: SystemTime) -> Reply {
        while self
            .recent
            .front()
            .is_some_and(|sent| now.duration_since(*sent).is_ok_and(|age| age > RATE_WINDOW))
        {
            self.recent.pop_front();
        }
        self.recent.push_back(now);
        let reply = |id: u64, response: Response| Reply {
            v: PROTOCOL_VERSION,
            id,
            response,
        };
        if self.recent.len() > MAX_REQUESTS {
            return reply(0, refused(Refusal::TooFast, "too many requests; wait"));
        }
        let envelope: Envelope = match serde_json::from_slice(frame) {
            Ok(envelope) => envelope,
            Err(_) => {
                return reply(
                    0,
                    refused(Refusal::Malformed, "not a request of protocol 1"),
                );
            }
        };
        if envelope.v != PROTOCOL_VERSION {
            return reply(
                envelope.id,
                refused(Refusal::Version, "this service speaks protocol 1"),
            );
        }
        let response = match envelope.request {
            Request::Hello => Response::Welcome {
                version: PROTOCOL_VERSION,
                dev: cfg!(feature = "dev"),
            },
            Request::Plan { rules } => self.plan(&rules, now),
            Request::Select { plan, items } => self.select(&plan, &items),
            Request::Execute {
                plan,
                token,
                items,
                simulate,
            } => self.execute(&plan, &token, &items, simulate, now),
            Request::Report => match base::load_scheduled_report(&self.service.places) {
                Ok(Some(report)) => Response::Report {
                    at: Some(seconds(report.at)),
                    items: report.items,
                    bytes: report.bytes,
                },
                Ok(None) => Response::Report {
                    at: None,
                    items: 0,
                    bytes: 0,
                },
                Err(error) => refused(Refusal::Failed, &error),
            },
            Request::Task { task, simulate } => {
                if !self.service.tasks.contains(&task) {
                    refused(Refusal::OutOfScope, "a task this service does not run")
                } else {
                    match base::run_admin_maintenance(&task, simulate) {
                        Ok(output) => Response::TaskDone {
                            simulated: simulate,
                            output,
                        },
                        Err(base::MaintenanceError::NotOffered) => {
                            refused(Refusal::OutOfScope, "not a task of this system")
                        }
                        Err(error) => refused(Refusal::Failed, &format!("{error:?}")),
                    }
                }
            }
        };
        reply(envelope.id, response)
    }

    fn plan(&mut self, asked: &[String], now: SystemTime) -> Response {
        if asked.is_empty() || asked.len() > MAX_RULES {
            return refused(Refusal::Malformed, "between 1 and 256 rule ids");
        }
        let mut chosen = Vec::new();
        for id in asked {
            match self.service.rules.iter().find(|rule| rule.id == *id) {
                Some(rule) => chosen.push(rule.clone()),
                None => return refused(Refusal::OutOfScope, "a rule this service does not run"),
            }
        }
        let plan = match base::scan_rules(
            &chosen,
            &self.service.env,
            &self.service.places.exclusions_file,
            now,
        ) {
            Ok(plan) => plan,
            Err(error) => return refused(Refusal::Failed, &format!("{error:?}")),
        };
        let id = plan.fingerprint();
        let response = Response::Planned {
            plan: id.clone(),
            expires_at: seconds(plan.expires_at),
            items: plan
                .candidates()
                .iter()
                .map(|candidate| PlanItem {
                    id: candidate.id.clone(),
                    rule: candidate.rule.clone(),
                    bytes: candidate.bytes,
                    path: candidate.path.clone(),
                    restorable: candidate.restorable,
                })
                .collect(),
        };
        if self.plans.len() == MAX_PLANS {
            self.plans.pop_front();
        }
        self.plans.push_back((id, plan));
        response
    }

    fn held(&mut self, id: &str) -> Option<&mut Plan> {
        self.plans
            .iter_mut()
            .find(|(held, _)| held == id)
            .map(|(_, plan)| plan)
    }

    fn select(&mut self, plan: &str, items: &[String]) -> Response {
        let Some(plan) = self.held(plan) else {
            return refused(Refusal::UnknownPlan, "no such plan on this connection");
        };
        match plan.issue_token(items) {
            Ok(token) => Response::Token { token },
            Err(error) => refused(Refusal::Token, &format!("{error:?}")),
        }
    }

    fn execute(
        &mut self,
        plan: &str,
        token: &str,
        items: &[String],
        simulate: bool,
        now: SystemTime,
    ) -> Response {
        let service = self.service;
        let Some(plan) = self.held(plan) else {
            return refused(Refusal::UnknownPlan, "no such plan on this connection");
        };
        let exclusions = match base::read_exclusions(&service.places.exclusions_file) {
            Ok(exclusions) => exclusions,
            Err(error) => return refused(Refusal::Failed, &error.to_string()),
        };
        let exclusion_refs: Vec<&str> = exclusions.iter().map(String::as_str).collect();
        // A list of running apps that cannot be read leaves every app
        // "unknown": items that need an app closed are then kept.
        let running = base::running_apps();
        let app_state = |name: &str| match &running {
            Ok(running) => running.state(name),
            Err(_) => AppState::Unknown,
        };
        let options = ExecuteOptions {
            simulate,
            now,
            home: &service.home,
            exclusions: &exclusion_refs,
            trash_dir: if service.settings.system_trash {
                &service.places.system_trash
            } else {
                &service.places.folder_trash
            },
            system_trash: service.settings.system_trash,
            vault_dir: &service.places.vault,
            journal_path: &service.places.journal,
            // The service never deletes for good and never seals: both are
            // left to the person's own session.
            permanent_confirmed: false,
            retention: Duration::from_secs(u64::from(service.settings.retention_days) * 86_400),
            app_state: &app_state,
            quarantine: None,
        };
        match base::execute(plan, token, items, &options) {
            Ok(report) => Response::Done {
                simulated: simulate,
                stopped: report.stopped,
                items: report
                    .entries
                    .into_iter()
                    .map(|entry| ItemResult {
                        id: entry.id,
                        result: entry.result,
                        reason: entry.reason,
                    })
                    .collect(),
            },
            Err(ExecuteError::Token(error)) => refused(Refusal::Token, &format!("{error:?}")),
            Err(error) => refused(Refusal::Failed, &error.to_string()),
        }
    }
}

/// Serves one connection until the client closes it. An unauthorized peer
/// gets one refusal and nothing else; a frame over the limit ends the
/// connection after its refusal.
pub fn serve<S: Read + Write>(
    service: &Service,
    peer: &PeerIdentity,
    stream: &mut S,
    clock: &dyn Fn() -> SystemTime,
) -> std::io::Result<()> {
    let send = |stream: &mut S, reply: &Reply| -> std::io::Result<()> {
        let bytes = serde_json::to_vec(reply).map_err(std::io::Error::other)?;
        write_frame(stream, &bytes)
    };
    let closing = |reason: Refusal, message: &str| Reply {
        v: PROTOCOL_VERSION,
        id: 0,
        response: refused(reason, message),
    };
    let Ok(mut session) = Session::open(service, peer) else {
        return send(
            stream,
            &closing(Refusal::Unauthorized, "this client is not accepted"),
        );
    };
    loop {
        match read_frame(stream) {
            Ok(frame) => {
                let reply = session.handle(&frame, clock());
                let too_fast = matches!(
                    reply.response,
                    Response::Refused {
                        reason: Refusal::TooFast,
                        ..
                    }
                );
                send(stream, &reply)?;
                if too_fast {
                    return Ok(());
                }
            }
            Err(FrameError::Closed) => return Ok(()),
            Err(FrameError::TooLarge(_)) => {
                return send(
                    stream,
                    &closing(Refusal::TooLarge, "a frame is at most 64 KB"),
                );
            }
            Err(FrameError::Io(error)) => return Err(error),
        }
    }
}
