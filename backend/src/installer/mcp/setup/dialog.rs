//! Asks the user to agree to a change, in a dialog their AI agent's app shows. Scanopy writes the
//! text and the user answers it. The agent does neither.

use std::collections::BTreeMap;
use std::sync::LazyLock;
use std::time::Duration;

use rmcp::{
    RoleServer,
    model::{
        CallToolResponse, CallToolResult, ContentBlock, ElicitRequest, ElicitRequestParams,
        ElicitResult, ElicitationAction, ElicitationSchema, InputRequest, InputRequiredResult,
        InputResponses, ProtocolVersion, RequestStateCodec, SealOptions,
    },
    service::RequestContext,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::server::servers::r#impl::setup_change::ServerSetupChange;

/// How long the dialog waits for the user. A later answer counts for nothing.
#[cfg(not(test))]
const WAIT: Duration = Duration::from_secs(10 * 60);
#[cfg(test)]
const WAIT: Duration = Duration::from_secs(3);

/// Seals what a dialog showed, with a key that lives as long as this process. The app keeps the
/// sealed text between the two calls, and can't write one of its own.
static SEAL: LazyLock<RequestStateCodec> = LazyLock::new(|| {
    RequestStateCodec::try_new(rand::random::<[u8; 32]>()).expect("the key is 32 bytes")
});

/// Names a question in a call that is repeated with its answer.
fn named(question: usize) -> String {
    format!("agreement-{question}")
}

/// What the dialog showed, as a repeated call brings it back.
#[derive(Serialize, Deserialize)]
struct Shown {
    change: String,
    questions: usize,
}

/// The user's agreement, as far as one tool call has it.
pub struct Dialog {
    context: RequestContext<RoleServer>,
    /// The tool call's arguments. An answer counts only for a call with the same ones.
    arguments: Vec<u8>,
    /// The answer a repeated call brought, and the change it answers.
    earlier: Option<(ElicitationAction, String)>,
}

/// What a dialog came to.
pub enum Answer {
    Agreed,
    /// The tool call ends with this.
    End(CallToolResponse),
}

impl Dialog {
    /// From 2026-07-28 on, MCP asks by ending the call: the app shows the dialog and repeats the
    /// call with the answer. The app sends back which change it showed, and the setup compares that
    /// with the change it would make now. An answer after `WAIT` counts for nothing.
    pub fn new(
        context: RequestContext<RoleServer>,
        arguments: Vec<u8>,
        answers: Option<InputResponses>,
        shown: Option<String>,
    ) -> Self {
        let shown = shown
            .and_then(|sealed| SEAL.open_with(&sealed, &arguments).ok())
            .and_then(|shown| serde_json::from_slice::<Shown>(&shown).ok());
        let earlier = answers.zip(shown).map(|(mut answers, shown)| {
            let mut action = |question| {
                answers
                    .remove(&named(question))
                    .and_then(|answer| serde_json::from_value::<ElicitResult>(answer).ok())
                    // A question the app left out has no answer.
                    .map_or(ElicitationAction::Cancel, |answer| answer.action)
            };
            let refusal = (0..shown.questions)
                .map(&mut action)
                .find(|action| *action != ElicitationAction::Accept);
            (refusal.unwrap_or(ElicitationAction::Accept), shown.change)
        });
        Self {
            context,
            arguments,
            earlier,
        }
    }

    /// The change a repeated call says the user accepted.
    pub fn accepted(&self) -> Option<String> {
        self.earlier
            .as_ref()
            .filter(|(action, _)| *action == ElicitationAction::Accept)
            .map(|(_, change)| change.clone())
    }

    /// Shows `change` to the user. Anything but their yes changes nothing.
    pub async fn ask(&mut self, change: &ServerSetupChange) -> Answer {
        // A no isn't asked again. A yes to another change is: this one is new to the user.
        match self.earlier.take() {
            Some((ElicitationAction::Accept, _)) | None => {}
            Some((action, _)) => return Answer::End(refused(Some(action), change)),
        }
        let has_dialog = self
            .context
            .client_capabilities()
            .and_then(|client| client.elicitation)
            .is_some_and(|dialogs| dialogs.supports_form());
        if !has_dialog || change.questions.is_empty() {
            return Answer::End(refused(None, change));
        }
        let Ok(no_fields) = ElicitationSchema::builder().build() else {
            return Answer::End(refused(None, change));
        };
        let questions =
            change
                .questions
                .iter()
                .map(|question| ElicitRequestParams::FormElicitationParams {
                    meta: None,
                    message: question.clone(),
                    requested_schema: no_fields.clone(),
                });
        let repeats_calls = self
            .context
            .protocol_version()
            .is_some_and(|version| version >= ProtocolVersion::V_2026_07_28);
        if repeats_calls {
            let shown = Shown {
                change: change.name.clone(),
                questions: change.questions.len(),
            };
            let requests: BTreeMap<_, _> = questions
                .map(|question| InputRequest::Elicitation(ElicitRequest::new(question)))
                .enumerate()
                .map(|(question, request)| (named(question), request))
                .collect();
            let sealed = SEAL.seal_with(
                json!(shown).to_string().as_bytes(),
                &SealOptions::new()
                    .associated_data(&self.arguments)
                    .ttl(WAIT),
            );
            return Answer::End(InputRequiredResult::new(Some(requests), Some(sealed)).into());
        }
        let peer = self.context.peer.clone();
        for question in questions {
            let answer = tokio::select! {
                answer = peer.create_elicitation_with_timeout(question, Some(WAIT)) => answer.ok(),
                // The app gave up on the call, so a yes after this has nobody to act for.
                () = self.context.ct.cancelled() => None,
            };
            match answer.map(|answer| answer.action) {
                Some(ElicitationAction::Accept) => {}
                action => return Answer::End(refused(action, change)),
            }
        }
        Answer::Agreed
    }
}

/// The agent's answer when the user didn't agree. It names the page where they can make the change
/// themselves, unless they said no.
fn refused(action: Option<ElicitationAction>, change: &ServerSetupChange) -> CallToolResponse {
    let answer: Value = if action == Some(ElicitationAction::Decline) {
        json!({
            "status": "The user declined this change, so this step wasn't done.",
            "next": "Ask the user what they want instead. Don't repeat this call unless they ask for it.",
        })
    } else {
        json!({
            "status": "This setup changes something only the user can agree to, and no answer came from them here. This step wasn't done.",
            "effects": change.effects,
            "link": change.link,
            "next": "Give the user the link, and the effects word for word. They make the change on that page. When they say it's done, repeat this call.",
        })
    };
    CallToolResult::success(vec![ContentBlock::text(answer.to_string())]).into()
}
