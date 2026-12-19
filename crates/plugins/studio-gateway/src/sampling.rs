use std::num::NonZeroU32;

use studio_ports::inference::Sampling;

use crate::error::GatewayError;

const MOST_STOPS: usize = 16;
const MOST_STOP_CHARS: usize = 256;
const MOST_TOP_K: i64 = 1000;

#[derive(Default)]
pub struct Asked {
    pub temperature: Option<f64>,
    pub top_p: Option<f64>,
    pub top_k: Option<i64>,
    pub stop: Vec<String>,
    pub seed: Option<i64>,
    pub response_format: Option<String>,
    pub thinking_budget: Option<u32>,
}

fn invalid(message: String) -> GatewayError {
    GatewayError::InvalidRequest(message)
}

impl Asked {
    pub fn checked(self, stop_field: &str) -> Result<Sampling, GatewayError> {
        if let Some(temperature) = self
            .temperature
            .filter(|value| !(0.0..=2.0).contains(value))
        {
            return Err(invalid(format!(
                "temperature is {temperature}; it must be from 0 to 2."
            )));
        }
        if let Some(top_p) = self.top_p.filter(|value| !(*value > 0.0 && *value <= 1.0)) {
            return Err(invalid(format!(
                "top_p is {top_p}; it must be above 0 and at most 1."
            )));
        }
        let top_k = match self.top_k {
            None => None,
            Some(value) if value <= 0 => None,
            Some(value) if value > MOST_TOP_K => {
                return Err(invalid(format!(
                    "top_k is {value}; the gateway accepts at most {MOST_TOP_K}."
                )));
            }
            Some(value) => u32::try_from(value).ok(),
        };
        if self.stop.len() > MOST_STOPS {
            return Err(invalid(format!(
                "{stop_field} holds {} sequences; the gateway accepts at most {MOST_STOPS}.",
                self.stop.len()
            )));
        }
        if self
            .stop
            .iter()
            .any(|stop| stop.is_empty() || stop.chars().count() > MOST_STOP_CHARS)
        {
            return Err(invalid(format!(
                "Each of {stop_field} must be 1 to {MOST_STOP_CHARS} characters."
            )));
        }
        let thinking_budget = match self.thinking_budget {
            None => None,
            Some(budget) => Some(NonZeroU32::new(budget).ok_or_else(|| {
                invalid("The thinking budget must be at least 1 token.".to_owned())
            })?),
        };
        Ok(Sampling {
            temperature: self.temperature,
            top_p: self.top_p,
            top_k,
            stop: self.stop,
            seed: self.seed,
            response_format: self.response_format,
            thinking_budget,
        })
    }
}
