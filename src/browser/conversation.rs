use super::*;
use crate::intent::{OrderField, OrderProblem};
use fission::op::{AlignItems, JustifyContent};

pub(super) const TRANSCRIPT: &str = "bartender.conversation";
const LATEST_TURN: &str = "bartender.latest-turn";
pub(super) const REVIEW_CARD: &str = "bartender.review-card";

pub(super) fn show_latest(ctx: &mut ReducerContext<AppState>) {
    ctx.effects.scroll_into_view(ScrollIntoViewRequest {
        container: Some(WidgetId::explicit(TRANSCRIPT)),
        target: WidgetId::explicit(LATEST_TURN),
        axis: ScrollAxis::Vertical,
        alignment: ScrollAlignment::End,
        padding: [0.0; 4],
        behavior: ScrollBehavior::Instant,
        if_needed: true,
    });
}

#[derive(Debug)]
pub(super) struct OrderTurn {
    pub message: String,
    pub evidence: Option<String>,
    pub response: Option<OrderProblem>,
    pub solana_question: Option<crate::solana::Clarify>,
    pub explanation: Option<Read<crate::exploration::ExploreAnswer>>,
    pub note: Option<&'static str>,
    pub order_turn: bool,
}

pub(super) fn show_review(ctx: &mut ReducerContext<AppState>) {
    ctx.effects.scroll_into_view(ScrollIntoViewRequest {
        container: Some(WidgetId::explicit(TRANSCRIPT)),
        target: WidgetId::explicit(REVIEW_CARD),
        axis: ScrollAxis::Vertical,
        alignment: ScrollAlignment::Start,
        padding: [0.0; 4],
        behavior: ScrollBehavior::Instant,
        if_needed: false,
    });
}

impl OrderTurn {
    pub fn new(message: String, previous: Option<&Self>, market: &Market) -> Self {
        let evidence = previous
            .and_then(|turn| turn.response.as_ref())
            .and_then(|response| response.field)
            .map_or_else(
                || message.clone(),
                |field| field.reply_evidence(&message, market),
            );
        Self {
            message,
            evidence: Some(evidence),
            response: None,
            solana_question: None,
            explanation: None,
            note: None,
            order_turn: true,
        }
    }

    pub fn resolved(message: String, evidence: Option<String>) -> Self {
        let order_turn = evidence.is_some();
        Self {
            message,
            evidence,
            response: None,
            solana_question: None,
            explanation: None,
            note: None,
            order_turn,
        }
    }
}

pub(super) fn note(state: &mut AppState, ctx: &mut ReducerContext<AppState>, key: &'static str) {
    note_with_evidence(state, ctx, key, None);
}

pub(super) fn solana_question_key(question: crate::solana::Clarify) -> &'static str {
    use crate::solana::Clarify::*;
    match question {
        Amount => "sol_ask_amount",
        Recipient => "sol_ask_recipient",
        Unsupported => "sol_ask_supported",
        Network => "sol_ask_network",
    }
}

pub(super) fn note_with_evidence(
    state: &mut AppState,
    ctx: &mut ReducerContext<AppState>,
    key: &'static str,
    evidence: Option<String>,
) {
    let mut turn = OrderTurn::resolved(std::mem::take(&mut state.text), evidence);
    turn.note = Some(key);
    state.conversation.push(turn);
    state.error = None;
    show_latest(ctx);
}

pub(super) struct Conversation {
    pub width: f32,
}

impl From<Conversation> for Widget {
    fn from(conversation: Conversation) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let theme = &view.env().theme.tokens;
        let state = view.state();
        let mut children: Vec<Widget> = Vec::new();
        for turn in &state.conversation {
            children.push(
                Message {
                    text: turn.message.clone(),
                    user: true,
                    width: conversation.width,
                }
                .into(),
            );
            if let Some(question) = turn.solana_question {
                children.push(
                    Message {
                        text: super::screen::translated(view.env(), solana_question_key(question)),
                        user: false,
                        width: conversation.width,
                    }
                    .into(),
                );
            }
            if let Some(response) = &turn.response {
                let text = response.field.map_or_else(
                    || response.message.clone(),
                    |field| {
                        let symbol = state
                            .market
                            .as_ref()
                            .map_or("GNS", |market| market.symbol.as_str());
                        super::screen::translated(view.env(), question_key(field))
                            .replace("{token}", symbol)
                    },
                );
                children.push(
                    Message {
                        text,
                        user: false,
                        width: conversation.width,
                    }
                    .into(),
                );
            }
            if let Some(text) = turn.explanation.as_ref().and_then(|answer| {
                super::exploration::reply(answer, view.env(), state.market.as_ref())
            }) {
                children.push(
                    Message {
                        text,
                        user: false,
                        width: conversation.width,
                    }
                    .into(),
                );
            }
            if let Some(key) = turn.note {
                children.push(
                    Message {
                        text: super::screen::translated(view.env(), key),
                        user: false,
                        width: conversation.width,
                    }
                    .into(),
                );
            }
        }
        if matches!(state.stage, Stage::Draft)
            && state.conversation.last().is_some_and(|turn| matches!(
                &turn.explanation,
                Some(Read::Ready(answer)) if matches!(answer.pool, Some(crate::exploration::PoolLookup::Quoted(_)))
            ))
            && super::exploration::latest_swap(state).is_some()
        {
            children.push(super::screen::action(
                "draft_this_swap", "draft-explored-swap",
                ctx.bind(super::exploration::ChooseExploredSwap(super::screen::translated(view.env(), "draft_this_swap")), reduce!(super::exploration::choose_swap)),
                false, true,
            ));
        }
        if state.pending_quote.is_some() && tavern::signer(state).is_none() {
            children.push(
                Message {
                    text: super::screen::translated(view.env(), "order_ready"),
                    user: false,
                    width: conversation.width,
                }
                .into(),
            );
        }
        if state.solana.draft.is_some() && state.solana.account.is_none() {
            children.push(
                Message {
                    text: super::screen::translated(view.env(), "sol_connect_to_review"),
                    user: false,
                    width: conversation.width,
                }
                .into(),
            );
        }
        if let Some(last) = children.pop() {
            children.push(last.id(WidgetId::explicit(LATEST_TURN)));
        }
        Column {
            gap: Some(theme.spacing.m),
            children,
            ..Default::default()
        }
        .into()
    }
}

struct Message {
    text: String,
    user: bool,
    width: f32,
}

impl From<Message> for Widget {
    fn from(message: Message) -> Self {
        let (_, view) = fission::build::current::<AppState>();
        let theme = &view.env().theme.tokens;
        let content = Column {
            gap: Some(theme.spacing.xs),
            align_items: AlignItems::Start,
            children: widgets![
                Text::new(super::screen::tr(if message.user {
                    "you"
                } else {
                    "title"
                }))
                .color(theme.colors.heading)
                .weight(700)
                .size(theme.typography.font_size_xs),
                Text::new(super::screen::wrappable(&message.text))
                    .max_width((message.width - 2.0 * theme.spacing.m).max(1.0))
                    .wrap(true),
            ],
            ..Default::default()
        };
        let mut bubble = Container::new(content).padding_all(theme.spacing.m);
        if message.user {
            bubble = bubble
                .bg(theme.colors.surface)
                .border(theme.colors.border, 1.0)
                .border_radius(theme.radii.medium);
        }
        Row {
            justify_content: if message.user {
                JustifyContent::End
            } else {
                JustifyContent::Start
            },
            children: vec![bubble.into()],
            ..Default::default()
        }
        .into()
    }
}

fn question_key(field: OrderField) -> &'static str {
    match field {
        OrderField::InputToken => "ask_input_token",
        OrderField::OutputToken => "ask_output_token",
        OrderField::Recipient => "ask_recipient",
        OrderField::InputAmount => "ask_input_amount",
        OrderField::MinimumOutput => "ask_minimum",
        OrderField::Split => "ask_split",
        OrderField::Stake => "ask_stake",
    }
}
