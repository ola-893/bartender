use super::*;
use crate::intent::{OrderField, OrderProblem};
use fission::op::{AlignItems, JustifyContent};

pub(super) const TRANSCRIPT: &str = "bartender.conversation";
const LATEST_TURN: &str = "bartender.latest-turn";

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
    pub evidence: String,
    pub response: Option<OrderProblem>,
    pub solana_question: Option<crate::solana::Clarify>,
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
            evidence,
            response: None,
            solana_question: None,
        }
    }
}

pub(super) struct Conversation;

impl From<Conversation> for Widget {
    fn from(_: Conversation) -> Self {
        let (_, view) = fission::build::current::<AppState>();
        let theme = &view.env().theme.tokens;
        let state = view.state();
        let mut children: Vec<Widget> = Vec::new();
        for turn in &state.conversation {
            children.push(
                Message {
                    text: turn.message.clone(),
                    user: true,
                }
                .into(),
            );
            if let Some(question) = turn.solana_question {
                use crate::solana::Clarify::*;
                let key = match question {
                    Amount => "sol_ask_amount",
                    Recipient => "sol_ask_recipient",
                    Unsupported => "sol_ask_supported",
                    Network => "sol_ask_network",
                };
                children.push(
                    Message {
                        text: super::screen::translated(view.env(), key),
                        user: false,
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
                children.push(Message { text, user: false }.into());
            }
        }
        if state.pending_quote.is_some() && tavern::signer(state).is_none() {
            children.push(
                Message {
                    text: super::screen::translated(view.env(), "order_ready"),
                    user: false,
                }
                .into(),
            );
        }
        if state.solana.draft.is_some() && state.solana.account.is_none() {
            children.push(
                Message {
                    text: super::screen::translated(view.env(), "sol_connect_to_review"),
                    user: false,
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
                Text::new(super::screen::wrappable(&message.text)).wrap(true),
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
