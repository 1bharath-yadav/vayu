//! Gemini Live WebSocket adapter (`gemini-live 0.1.9`, rustls/ring + webpki roots — no OpenSSL).

use std::collections::VecDeque;

use gemini_live::session::{ReconnectPolicy, Session, SessionConfig};
use gemini_live::transport::{Auth, TransportConfig};
use gemini_live::types::{
    ActivityHandling, AudioTranscriptionConfig, Content, ContextWindowCompressionConfig,
    FunctionDeclaration, FunctionResponse, GenerationConfig, MediaResolution, Modality, Part,
    RealtimeInputConfig, ServerEvent, SessionResumptionConfig, SetupConfig, SlidingWindow,
    ThinkingConfig, ThinkingLevel, Tool, TurnCoverage,
};
use serde_json::Value;
use vayu_core::{Result, VayuError};

use crate::{LiveEvent, LiveFut, LiveSessionConfig, RealtimeSession, normalize_model_name};

const GEMINI_API_KEY_PATH: &str =
    "/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";

fn resolve_gemini_endpoint(base_url: &str) -> gemini_live::transport::Endpoint {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return gemini_live::transport::Endpoint::GeminiApi;
    }
    let full = if let Some((_, rest)) = trimmed.split_once("://")
        && !rest.contains('/')
        && !rest.contains('?')
    {
        format!("{trimmed}{GEMINI_API_KEY_PATH}")
    } else {
        trimmed.to_string()
    };
    gemini_live::transport::Endpoint::Custom(full)
}

fn build_system_instruction(text: String) -> Option<Content> {
    if text.trim().is_empty() {
        None
    } else {
        Some(Content {
            role: None,
            parts: vec![Part { text: Some(text), inline_data: None }],
        })
    }
}

pub struct GeminiLiveSession {
    session: Session,
    pending: VecDeque<LiveEvent>,
}

impl GeminiLiveSession {
    pub async fn connect(cfg: LiveSessionConfig) -> Result<Self> {
        if cfg.api_key.trim().is_empty() {
            return Err(VayuError::InvalidArgs(
                "missing GEMINI_API_KEY / VAYU_LIVE_API_KEY for live session".into(),
            ));
        }
        let thinking_level = cfg
            .thinking_level
            .parse::<ThinkingLevel>()
            .unwrap_or(ThinkingLevel::Minimal);
        let tools = if cfg.tools.is_empty() {
            None
        } else {
            let decls = cfg
                .tools
                .into_iter()
                .map(|t| FunctionDeclaration {
                    name: t.name,
                    description: t.description,
                    parameters: t.parameters,
                    scheduling: None,
                    behavior: None,
                })
                .collect();
            Some(vec![Tool::FunctionDeclarations(decls)])
        };
        let system_instruction = build_system_instruction(cfg.system_instruction);
        let setup = SetupConfig {
            model: normalize_model_name(&cfg.model),
            generation_config: Some(GenerationConfig {
                response_modalities: Some(vec![Modality::Audio]),
                thinking_config: Some(ThinkingConfig {
                    thinking_level: Some(thinking_level),
                    ..Default::default()
                }),
                // Opensky benchmark: high visual resolution raises small-button grounding from 32/48 -> 43/48.
                media_resolution: Some(MediaResolution::MediaResolutionHigh),
                ..Default::default()
            }),
            system_instruction,
            tools,
            // Prevent hard ~2 min audio+video drops at the 128k-token ceiling; system_instruction stays pinned.
            context_window_compression: Some(ContextWindowCompressionConfig {
                trigger_tokens: Some(64_000),
                sliding_window: Some(SlidingWindow { target_tokens: Some(32_000) }),
            }),
            // Include video frames sent between speech bursts so post-tool frames are never dropped.
            realtime_input_config: Some(RealtimeInputConfig {
                activity_handling: Some(ActivityHandling::StartOfActivityInterrupts),
                turn_coverage: Some(TurnCoverage::TurnIncludesAllInput),
                ..Default::default()
            }),
            session_resumption: Some(SessionResumptionConfig::default()),
            input_audio_transcription: Some(AudioTranscriptionConfig::default()),
            output_audio_transcription: Some(AudioTranscriptionConfig::default()),
            ..Default::default()
        };
        let endpoint = resolve_gemini_endpoint(&cfg.base_url);
        let session = Session::connect(SessionConfig {
            transport: TransportConfig {
                endpoint,
                auth: Auth::ApiKey(cfg.api_key),
                ..Default::default()
            },
            setup,
            reconnect: ReconnectPolicy::default(),
        })
        .await
        .map_err(|e| VayuError::Runtime(format!("gemini-live connect failed: {e}")))?;
        Ok(Self { session, pending: VecDeque::new() })
    }

    /// Cheap non-blocking cloneable sender handle for spawning async tool responses / context injections.
    pub fn tx_session(&self) -> GeminiTx {
        GeminiTx(self.session.clone())
    }
}

#[derive(Clone)]
pub struct GeminiTx(Session);

impl GeminiTx {
    pub async fn send_audio(&self, pcm_16k_s16: &[u8]) -> Result<()> {
        self.0
            .send_audio(pcm_16k_s16)
            .await
            .map_err(|e| VayuError::Runtime(format!("send_audio failed: {e}")))
    }

    pub async fn send_frame(&self, jpeg: &[u8]) -> Result<()> {
        self.0
            .send_video(jpeg, "image/jpeg")
            .await
            .map_err(|e| VayuError::Runtime(format!("send_frame failed: {e}")))
    }

    pub async fn send_tool_response(&self, id: &str, name: &str, payload: Value) -> Result<()> {
        self.0
            .send_tool_response(vec![FunctionResponse {
                id: id.to_string(),
                name: name.to_string(),
                response: payload,
            }])
            .await
            .map_err(|e| VayuError::Runtime(format!("send_tool_response failed: {e}")))
    }

    pub async fn send_context(&self, text: &str) -> Result<()> {
        self.0
            .send_text(text)
            .await
            .map_err(|e| VayuError::Runtime(format!("send_context failed: {e}")))
    }
}

fn map_server_event(ev: ServerEvent, out: &mut VecDeque<LiveEvent>) {
    match ev {
        ServerEvent::SetupComplete => out.push_back(LiveEvent::SetupComplete),
        ServerEvent::ModelAudio(bytes) => out.push_back(LiveEvent::AudioOut(bytes.to_vec())),
        ServerEvent::ModelText(text) => {
            out.push_back(LiveEvent::Transcript { text, is_user: false, finished: false });
        }
        ServerEvent::InputTranscription(text) => {
            out.push_back(LiveEvent::Transcript { text, is_user: true, finished: false });
        }
        ServerEvent::InputTranscriptionFinished => {
            out.push_back(LiveEvent::Transcript {
                text: String::new(),
                is_user: true,
                finished: true,
            });
        }
        ServerEvent::OutputTranscription(text) => {
            out.push_back(LiveEvent::Transcript { text, is_user: false, finished: false });
        }
        ServerEvent::ToolCall(calls) => {
            for c in calls {
                out.push_back(LiveEvent::ToolCall { id: c.id, name: c.name, args: c.args });
            }
        }
        ServerEvent::ToolCallCancellation(ids) => out.push_back(LiveEvent::ToolCallCancelled(ids)),
        ServerEvent::Interrupted => out.push_back(LiveEvent::Interrupted),
        ServerEvent::TurnComplete => {
            out.push_back(LiveEvent::TurnComplete);
        }
        ServerEvent::GoAway { time_left } => out.push_back(LiveEvent::GoAway {
            time_left_ms: time_left.map(|d| d.as_millis() as u64),
        }),
        ServerEvent::Error(e) => out.push_back(LiveEvent::Error(e.message)),
        ServerEvent::Closed { reason } => out.push_back(LiveEvent::Closed { reason }),
        _ => {}
    }
}

impl RealtimeSession for GeminiLiveSession {
    fn send_audio<'a>(&'a self, pcm_16k_s16: &'a [u8]) -> LiveFut<'a, Result<()>> {
        Box::pin(async move {
            self.session
                .send_audio(pcm_16k_s16)
                .await
                .map_err(|e| VayuError::Runtime(format!("send_audio failed: {e}")))
        })
    }

    fn send_frame<'a>(&'a self, jpeg: &'a [u8]) -> LiveFut<'a, Result<()>> {
        Box::pin(async move {
            self.session
                .send_video(jpeg, "image/jpeg")
                .await
                .map_err(|e| VayuError::Runtime(format!("send_frame failed: {e}")))
        })
    }

    fn send_tool_response<'a>(
        &'a self,
        call_id: &'a str,
        name: &'a str,
        payload: Value,
    ) -> LiveFut<'a, Result<()>> {
        let id = call_id.to_string();
        let name = name.to_string();
        Box::pin(async move {
            self.session
                .send_tool_response(vec![FunctionResponse { id, name, response: payload }])
                .await
                .map_err(|e| VayuError::Runtime(format!("send_tool_response failed: {e}")))
        })
    }

    /// Uses `realtimeInput.text` rather than `clientContent`, which Gemini 3.1+ restricts
    /// to initial history bootstrap only.
    fn send_context<'a>(&'a self, text: &'a str) -> LiveFut<'a, Result<()>> {
        let body = text.to_string();
        Box::pin(async move {
            self.session
                .send_text(&body)
                .await
                .map_err(|e| VayuError::Runtime(format!("send_context failed: {e}")))
        })
    }

    fn send_activity_start(&self) -> LiveFut<'_, Result<()>> {
        Box::pin(async move {
            self.session
                .activity_start()
                .await
                .map_err(|e| VayuError::Runtime(format!("activity_start failed: {e}")))
        })
    }

    fn send_activity_end(&self) -> LiveFut<'_, Result<()>> {
        Box::pin(async move {
            self.session
                .activity_end()
                .await
                .map_err(|e| VayuError::Runtime(format!("activity_end failed: {e}")))
        })
    }

    fn recv_event(&mut self) -> LiveFut<'_, Option<LiveEvent>> {
        Box::pin(async move {
            if let Some(ev) = self.pending.pop_front() {
                return Some(ev);
            }
            loop {
                let raw = self.session.next_event().await?;
                map_server_event(raw, &mut self.pending);
                if let Some(ev) = self.pending.pop_front() {
                    return Some(ev);
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_instruction_omits_user_role() {
        let content = build_system_instruction("system-only context".into()).unwrap();
        assert_eq!(content.role, None);
        assert_eq!(content.parts[0].text.as_deref(), Some("system-only context"));
        assert!(build_system_instruction("  ".into()).is_none());
    }

    #[test]
    fn resolves_custom_gemini_endpoint_preserving_explicit_path() {
        assert_eq!(
            resolve_gemini_endpoint(""),
            gemini_live::transport::Endpoint::GeminiApi
        );
        assert_eq!(
            resolve_gemini_endpoint("wss://proxy.example.com/"),
            gemini_live::transport::Endpoint::Custom(format!(
                "wss://proxy.example.com{GEMINI_API_KEY_PATH}"
            ))
        );
        assert_eq!(
            resolve_gemini_endpoint("wss://proxy.example.com/custom/ws"),
            gemini_live::transport::Endpoint::Custom("wss://proxy.example.com/custom/ws".into())
        );
    }
    use std::time::Duration;

    #[tokio::test]
    #[ignore = "live network check requiring GEMINI_API_KEY"]
    async fn live_handshake_gemini_4_live() {
        let key = vayu_core::config::resolve_live_api_key().expect("GEMINI_API_KEY must be set");
        let mut s = GeminiLiveSession::connect(LiveSessionConfig {
            api_key: key,
            base_url: String::new(),
            model: "gemini-4-live".into(),
            thinking_level: "minimal".into(),
            system_instruction: "Reply in one short sentence.".into(),
            tools: vec![
                crate::LiveToolSpec {
                    name: "point_at".into(),
                    description: "Point at normalized [0..1000] screen coords".into(),
                    parameters: serde_json::json!({
                        "type": "OBJECT",
                        "properties": {
                            "x": { "type": "NUMBER" },
                            "y": { "type": "NUMBER" },
                            "label": { "type": "STRING" }
                        },
                        "required": ["x", "y"]
                    }),
                },
                crate::LiveToolSpec {
                    name: "delegate_task".into(),
                    description: "Delegate a long task asynchronously".into(),
                    parameters: serde_json::json!({
                        "type": "OBJECT",
                        "properties": { "prompt": { "type": "STRING" } },
                        "required": ["prompt"]
                    }),
                },
            ],
        })
        .await
        .expect("connect should succeed");

        // `gemini_live::Session::connect()` already awaits `setupComplete` inside `do_handshake()`.
        assert_eq!(s.session.status(), gemini_live::SessionStatus::Connected);

        // Verify mid-session realtimeInput.text + tool declaration works without protocol error.
        s.send_context("Call the point_at tool with x=500, y=500, label='ok'. Do not ask questions.")
            .await
            .expect("send_context should succeed");
        let deadline = tokio::time::Instant::now() + Duration::from_secs(12);
        let mut saw_tool_call = false;
        let mut saw_error = None;
        while tokio::time::Instant::now() < deadline {
            match tokio::time::timeout(Duration::from_secs(6), s.recv_event()).await {
                Ok(Some(LiveEvent::ToolCall { id, name, args })) => {
                    println!("TOOL_CALL: {name} id={id} args={args}");
                    assert_eq!(name, "point_at");
                    saw_tool_call = true;
                    s.send_tool_response(&id, &name, serde_json::json!({ "ok": true }))
                        .await
                        .expect("send_tool_response should succeed");
                }
                Ok(Some(LiveEvent::AudioOut(b))) => {
                    println!("AUDIO_CHUNK: {} bytes", b.len());
                }
                Ok(Some(LiveEvent::Transcript { text, is_user, .. })) => {
                    println!("TRANSCRIPT (user={is_user}): {text}");
                }
                Ok(Some(LiveEvent::TurnComplete)) => {
                    println!("TURN_COMPLETE");
                    if saw_tool_call {
                        break;
                    }
                }
                Ok(Some(LiveEvent::Error(e))) => {
                    saw_error = Some(e);
                    break;
                }
                Ok(Some(LiveEvent::Closed { reason })) => {
                    println!("CLOSED: {reason}");
                    break;
                }
                Ok(Some(other)) => println!("OTHER: {other:?}"),
                _ => break,
            }
        }
        assert!(saw_error.is_none(), "live error: {saw_error:?}");
        assert!(saw_tool_call, "expected point_at ToolCall from gemini-4-live");
    }
}
