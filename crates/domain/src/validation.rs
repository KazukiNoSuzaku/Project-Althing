use std::{borrow::Cow, fmt};

/// A user-facing validation failure on a single field.
///
/// `field` matches the request's JSON field name so the frontend can show the
/// message next to the right input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    pub field: Cow<'static, str>,
    pub message: String,
}

impl ValidationError {
    pub fn new(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            field: Cow::Borrowed(field),
            message: message.into(),
        }
    }

    /// The same error reported against another field name, e.g. to point
    /// at one item of a list (`posts.2.body`).
    #[must_use]
    pub fn at(mut self, field: String) -> Self {
        self.field = Cow::Owned(field);
        self
    }
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

impl std::error::Error for ValidationError {}

/// Collects every validation failure in a request instead of stopping at the
/// first one, so a form can highlight all invalid fields at once.
#[derive(Debug, Default)]
pub struct Validator {
    errors: Vec<ValidationError>,
}

impl Validator {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records the error (if any) and returns the value (if valid).
    pub fn check<T>(&mut self, result: Result<T, ValidationError>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                self.errors.push(error);
                None
            }
        }
    }

    pub fn push(&mut self, error: ValidationError) {
        self.errors.push(error);
    }

    /// `Ok(())` if nothing failed, otherwise every recorded error.
    pub fn finish(self) -> Result<(), Vec<ValidationError>> {
        if self.errors.is_empty() {
            Ok(())
        } else {
            Err(self.errors)
        }
    }
}
