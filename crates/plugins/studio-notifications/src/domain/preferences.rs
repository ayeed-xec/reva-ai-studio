use serde::{Deserialize, Serialize};
use studio_ports::notifier::ChannelName;
use time::{Duration, OffsetDateTime, Time, UtcOffset};

use super::Invalid;

const MINUTES_PER_HOUR: u16 = 60;
const SECONDS_PER_MINUTE: i32 = 60;
const EARLIEST_OFFSET_MINUTES: i16 = -720;
const LATEST_OFFSET_MINUTES: i16 = 840;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "notifications_channel", rename_all = "snake_case")]
pub(crate) enum ChannelKind {
    Email,
    Teams,
    Muted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Channel {
    Email,
    Teams(ChannelName),
    Muted,
}

impl Channel {
    pub(crate) fn new(kind: ChannelKind, teams_channel: Option<String>) -> Result<Self, Invalid> {
        match kind {
            ChannelKind::Email => Ok(Self::Email),
            ChannelKind::Muted => Ok(Self::Muted),
            ChannelKind::Teams => {
                let name = teams_channel.ok_or(Invalid::TeamsChannelMissing)?;
                ChannelName::new(name.clone())
                    .map(Self::Teams)
                    .map_err(|_| Invalid::TeamsChannelName(name))
            }
        }
    }

    pub(crate) fn kind(&self) -> ChannelKind {
        match self {
            Self::Email => ChannelKind::Email,
            Self::Teams(_) => ChannelKind::Teams,
            Self::Muted => ChannelKind::Muted,
        }
    }

    pub(crate) fn teams_channel(&self) -> Option<&ChannelName> {
        match self {
            Self::Teams(channel) => Some(channel),
            Self::Email | Self::Muted => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct QuietHours {
    from: Time,
    until: Time,
}

impl QuietHours {
    pub(crate) fn from_minutes(from: u16, until: u16) -> Result<Self, Invalid> {
        if from == until {
            return Err(Invalid::QuietHoursEmpty);
        }
        Ok(Self {
            from: time_of_day(from)?,
            until: time_of_day(until)?,
        })
    }

    pub(crate) fn minutes(self) -> (u16, u16) {
        (minute_of_day(self.from), minute_of_day(self.until))
    }

    pub(crate) fn release(self, now: OffsetDateTime, offset: UtcOffset) -> OffsetDateTime {
        let local = now.to_offset(offset);
        let time = local.time();
        let quiet = if self.from < self.until {
            self.from <= time && time < self.until
        } else {
            self.from <= time || time < self.until
        };
        if !quiet {
            return now;
        }
        let end_today = local.replace_time(self.until);
        let end = if end_today > local {
            end_today
        } else {
            end_today.saturating_add(Duration::DAY)
        };
        end.to_offset(UtcOffset::UTC)
    }
}

fn time_of_day(minutes: u16) -> Result<Time, Invalid> {
    let hour = u8::try_from(minutes / MINUTES_PER_HOUR).map_err(|_| Invalid::QuietHoursTime)?;
    let minute = u8::try_from(minutes % MINUTES_PER_HOUR).map_err(|_| Invalid::QuietHoursTime)?;
    Time::from_hms(hour, minute, 0).map_err(|_| Invalid::QuietHoursTime)
}

fn minute_of_day(time: Time) -> u16 {
    u16::from(time.hour()) * MINUTES_PER_HOUR + u16::from(time.minute())
}

pub(crate) fn utc_offset(minutes: i16) -> Result<UtcOffset, Invalid> {
    if !(EARLIEST_OFFSET_MINUTES..=LATEST_OFFSET_MINUTES).contains(&minutes) {
        return Err(Invalid::UtcOffset);
    }
    UtcOffset::from_whole_seconds(i32::from(minutes) * SECONDS_PER_MINUTE)
        .map_err(|_| Invalid::UtcOffset)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Preferences {
    pub channel: Channel,
    pub quiet_hours: Option<QuietHours>,
    pub utc_offset: UtcOffset,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            channel: Channel::Email,
            quiet_hours: None,
            utc_offset: UtcOffset::UTC,
        }
    }
}

impl Preferences {
    pub(crate) fn deliver_after(&self, now: OffsetDateTime) -> OffsetDateTime {
        self.quiet_hours
            .map_or(now, |quiet| quiet.release(now, self.utc_offset))
    }
}

#[cfg(test)]
mod tests {
    use time::{Duration, OffsetDateTime, UtcOffset};

    use super::{Channel, ChannelKind, Invalid, Preferences, QuietHours, utc_offset};

    const TEN_PM: u16 = 22 * 60;
    const SEVEN_AM: u16 = 7 * 60;
    const MONDAY_MIDNIGHT_UTC: i64 = 1_796_083_200;

    fn utc(hours: i64, minutes: i64) -> Result<OffsetDateTime, Box<dyn std::error::Error>> {
        Ok(OffsetDateTime::from_unix_timestamp(MONDAY_MIDNIGHT_UTC)?
            + Duration::hours(hours)
            + Duration::minutes(minutes))
    }

    fn overnight_in_india() -> Result<Preferences, Invalid> {
        Ok(Preferences {
            channel: Channel::Email,
            quiet_hours: Some(QuietHours::from_minutes(TEN_PM, SEVEN_AM)?),
            utc_offset: utc_offset(330)?,
        })
    }

    #[test]
    fn holds_a_message_sent_at_night_until_quiet_hours_end()
    -> Result<(), Box<dyn std::error::Error>> {
        let preferences = overnight_in_india()?;

        assert_eq!(preferences.deliver_after(utc(17, 0)?), utc(25, 30)?);
        assert_eq!(preferences.deliver_after(utc(22, 0)?), utc(25, 30)?);
        Ok(())
    }

    #[test]
    fn sends_a_daytime_message_at_once() -> Result<(), Box<dyn std::error::Error>> {
        let preferences = overnight_in_india()?;

        assert_eq!(preferences.deliver_after(utc(4, 0)?), utc(4, 0)?);
        assert_eq!(preferences.deliver_after(utc(1, 30)?), utc(1, 30)?);
        Ok(())
    }

    #[test]
    fn quiet_hours_within_one_day_end_the_same_day() -> Result<(), Box<dyn std::error::Error>> {
        let preferences = Preferences {
            quiet_hours: Some(QuietHours::from_minutes(13 * 60, 14 * 60)?),
            utc_offset: UtcOffset::UTC,
            ..Preferences::default()
        };

        assert_eq!(preferences.deliver_after(utc(13, 15)?), utc(14, 0)?);
        assert_eq!(preferences.deliver_after(utc(14, 0)?), utc(14, 0)?);
        Ok(())
    }

    #[test]
    fn without_quiet_hours_every_message_goes_at_once() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(Preferences::default().deliver_after(utc(3, 0)?), utc(3, 0)?);
        Ok(())
    }

    #[test]
    fn refuses_quiet_hours_that_are_empty_or_past_midnight() {
        assert_eq!(
            QuietHours::from_minutes(SEVEN_AM, SEVEN_AM),
            Err(Invalid::QuietHoursEmpty)
        );
        assert_eq!(
            QuietHours::from_minutes(TEN_PM, 24 * 60),
            Err(Invalid::QuietHoursTime)
        );
    }

    #[test]
    fn keeps_quiet_hours_as_minutes_after_midnight() -> Result<(), Invalid> {
        assert_eq!(
            QuietHours::from_minutes(TEN_PM, SEVEN_AM)?.minutes(),
            (TEN_PM, SEVEN_AM)
        );
        Ok(())
    }

    #[test]
    fn refuses_an_offset_no_time_zone_has() {
        assert_eq!(utc_offset(-721), Err(Invalid::UtcOffset));
        assert_eq!(utc_offset(841), Err(Invalid::UtcOffset));
        assert!(utc_offset(330).is_ok());
    }

    #[test]
    fn a_teams_preference_names_its_channel() {
        assert_eq!(
            Channel::new(ChannelKind::Teams, None),
            Err(Invalid::TeamsChannelMissing)
        );
        assert_eq!(
            Channel::new(ChannelKind::Teams, Some("Faculty AI".to_owned())),
            Err(Invalid::TeamsChannelName("Faculty AI".to_owned()))
        );
        assert_eq!(
            Channel::new(ChannelKind::Email, Some("faculty-ai".to_owned())),
            Ok(Channel::Email)
        );
    }
}
