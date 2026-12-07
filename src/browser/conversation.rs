use super::*;
use crate::intent::{human_units, OrderField, OrderProblem, INPUT_DECIMALS};
use crate::questions::Question;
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
    pub evidence: Option<String>,
    pub response: Option<OrderProblem>,
    pub solana_question: Option<crate::solana::Clarify>,
    pub explanation: Option<Explanation>,
}

#[derive(Debug)]
pub(super) enum Explanation {
    Guide(Question),
    Pool(Read<KegQuote>),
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
        }
    }
}

pub(super) fn ask(state: &mut AppState, question: Question, ctx: &mut ReducerContext<AppState>) {
    let explanation = match question {
        Question::PoolQuote => {
            state.stage = Stage::Quoting;
            ctx.effects
                .app(KEG, ())
                .on_ok(PoolAnswered.into())
                .on_err(PoolAnswerFailed.into());
            Explanation::Pool(Read::Loading)
        }
        _ => Explanation::Guide(question),
    };
    state.conversation.push(OrderTurn {
        message: std::mem::take(&mut state.text),
        evidence: None,
        response: None,
        solana_question: None,
        explanation: Some(explanation),
    });
    state.error = None;
    state.model_menu_open = false;
    show_latest(ctx);
}

#[fission_reducer(PoolAnswered)]
pub(super) fn pool_answered(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    let quote = ctx
        .input
        .job_ok(KEG)
        .ok_or("The pool quote was missing.".into());
    finish_pool(state, ctx, quote);
}

#[fission_reducer(PoolAnswerFailed)]
pub(super) fn pool_answer_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    let error = ctx
        .input
        .job_err(KEG)
        .unwrap_or_else(|| "Could not read the pool quote.".into());
    finish_pool(state, ctx, Err(error));
}

fn finish_pool(
    state: &mut AppState,
    ctx: &mut ReducerContext<AppState>,
    quote: Result<KegQuote, String>,
) {
    if let Some(OrderTurn {
        explanation: Some(Explanation::Pool(result @ Read::Loading)),
        ..
    }) = state.conversation.last_mut()
    {
        *result = match quote {
            Ok(quote)
                if state
                    .market
                    .as_ref()
                    .is_some_and(|market| market.chain == quote.chain) =>
            {
                Read::Ready(quote)
            }
            Ok(_) => Read::Failed("The pool quote belongs to a different network.".into()),
            Err(error) => Read::Failed(error),
        };
        state.stage = Stage::Draft;
        show_latest(ctx);
    }
}

impl Explanation {
    fn reply(&self, env: &Env, market: Option<&Market>) -> Option<String> {
        use super::screen::translated;
        let key = match self {
            Self::Guide(Question::Bitcoin) => "answer_bitcoin",
            Self::Guide(Question::Profit) => "answer_profit",
            Self::Guide(Question::Slippage) => "answer_slippage",
            Self::Guide(Question::Fees) => "answer_fees",
            Self::Guide(Question::Staking) => "answer_staking",
            Self::Guide(_) => "answer_help",
            Self::Pool(Read::Ready(quote)) => {
                let market = market?;
                let network = translated(
                    env,
                    if market.chain == crate::intent::ONYX {
                        "gno_onyx_title"
                    } else {
                        "gno_local_title"
                    },
                );
                return Some(
                    translated(env, "answer_pool")
                        .replace("{input}", &human_units(quote.input, INPUT_DECIMALS))
                        .replace("{output}", &human_units(quote.output, market.decimals))
                        .replace("{token}", &market.symbol)
                        .replace("{network}", &network),
                );
            }
            Self::Pool(Read::Failed(_)) => "answer_pool_unavailable",
            Self::Pool(_) => return None,
        };
        Some(translated(env, key))
    }
}

pub(super) struct Conversation {
    pub width: f32,
}

impl From<Conversation> for Widget {
    fn from(conversation: Conversation) -> Self {
        let (_, view) = fission::build::current::<AppState>();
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
            if let Some(text) = turn
                .explanation
                .as_ref()
                .and_then(|answer| answer.reply(view.env(), state.market.as_ref()))
            {
                children.push(
                    Message {
                        text,
                        user: false,
                        width: conversation.width,
                    }
                    .into(),
                );
            }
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
