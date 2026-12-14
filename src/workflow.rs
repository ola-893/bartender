use crate::intent::{Receipt, Review};

#[derive(Clone, Debug, Default)]
pub enum Stage {
    #[default]
    Draft,
    Interpreting,
    Exploring,
    Quoting,
    Discovering,
    Choosing(crate::remainder::RemainderOptions),
    Reviewing(Review),
    ReviewingSolana(crate::solana::Review),
    SigningSolana(crate::solana::Review),
    Signing(Review),
    Confirming {
        review: Review,
        hash: Option<String>,
    },
    Confirmed {
        receipt: Receipt,
        hash: Option<String>,
        terms: crate::intent::Terms,
    },
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
pub enum SigningFailure {
    BeforeSubmission(String),
    SubmissionUnknown(String),
}

impl SigningFailure {
    pub fn into_message(self) -> String {
        match self {
            Self::BeforeSubmission(message) | Self::SubmissionUnknown(message) => message,
        }
    }
}

impl Stage {
    pub fn is_review(&self) -> bool {
        matches!(self, Self::Reviewing(_) | Self::ReviewingSolana(_))
    }

    pub fn accepts_message(&self) -> bool {
        matches!(self, Self::Draft) || self.is_review()
    }
    pub fn begin_signing(&mut self, now: u64) -> Result<Review, &'static str> {
        let Self::Reviewing(review) = self else {
            return Err("Review the quoted terms before signing.");
        };
        if now >= review.terms.expires_at {
            return Err("The quote expired. Request a fresh quote.");
        }
        if review.terms.stake.is_some() && review.estimated_storage_ugnot.is_none() {
            return Err("Simulate the full staking plan before signing.");
        }
        let review = review.clone();
        *self = Self::Signing(review.clone());
        Ok(review)
    }

    pub fn signing_failed(&mut self, failure: SigningFailure) -> Option<String> {
        let Self::Signing(review) = self else {
            return None;
        };
        *self = match &failure {
            SigningFailure::BeforeSubmission(_) => Self::Reviewing(review.clone()),
            SigningFailure::SubmissionUnknown(_) => Self::Confirming {
                review: review.clone(),
                hash: None,
            },
        };
        Some(failure.into_message())
    }
}
