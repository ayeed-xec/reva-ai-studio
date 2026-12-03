use studio_auth::persona::Persona;
use studio_labs::LabStandings;
use studio_plugin::Clock;
use studio_ports::labs::{LabAccess, LabStanding};
use studio_ports::roster::PersonId;
use time::Duration;
use uuid::Uuid;

use crate::support::{Host, TestResult};

#[tokio::test]
async fn a_lab_code_is_open_only_to_students_of_its_batches_once_it_opens() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Persona::Admin, "Lab Admin").await?;
    let diya = host.sign_in(Persona::Student, "Diya Patel").await?;
    let kiran = host.sign_in(Persona::Student, "Kiran Shetty").await?;
    let (hers, his) = (Uuid::now_v7(), Uuid::now_v7());
    host.enrol(&diya, hers);
    host.enrol(&kiran, his);
    let lab = host.create_lab(&admin, "G21").await?;
    host.publish(&admin, (&lab, 1), hers, 1).await?;
    let standings = LabStandings::new(host.pool().clone(), host.roster.clone());
    let (now, tomorrow) = (host.clock.now(), host.clock.now() + Duration::days(1));
    let (diya, kiran) = (PersonId::from_uuid(diya.id), PersonId::from_uuid(kiran.id));
    let lab = Uuid::parse_str(&lab)?;

    let before = standings.standing("g21", diya, now).await?;
    let opened = standings.standing("g21", diya, tomorrow).await?;
    let other_batch = standings.standing("G21", kiran, tomorrow).await?;
    let unknown = standings.standing("g99", diya, tomorrow).await?;

    assert_eq!(
        before,
        LabStanding {
            labs: vec![lab],
            open_to_person: false,
            class_session: None
        }
    );
    assert_eq!(
        opened,
        LabStanding {
            labs: vec![lab],
            open_to_person: true,
            class_session: None
        }
    );
    assert_eq!(
        other_batch,
        LabStanding {
            labs: vec![lab],
            open_to_person: false,
            class_session: None
        }
    );
    assert_eq!(unknown, LabStanding::default());
    Ok(())
}
