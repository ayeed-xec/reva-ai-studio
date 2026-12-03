use axum::http::{Method, StatusCode};

use crate::{Studio, TestResult, cohort, faculty, text};

const THURSDAY_TEN: (i64, i64) = (3, 1);

#[tokio::test]
async fn publishing_a_shared_model_lab_is_ready_and_publishes_the_version() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let lab = studio
        .create_lab(&author, "G21", "Kannada news classification", "class_model")
        .await?;
    studio.bundle(&author, &lab, 1).await?;

    let published = studio.publish(&author, &lab, &cohort(), None).await?;
    let detail = studio
        .send(&author, Method::GET, &format!("/labs/{lab}"), None)
        .await?;

    assert_eq!(published.status, StatusCode::CREATED, "{}", published.body);
    assert_eq!(published.body["capacity"], "ready");
    assert!(detail.body["versions"][0]["published_at"].is_string());
    assert_eq!(detail.body["assignments"][0]["capacity"], "ready");
    Ok(())
}

#[tokio::test]
async fn publishing_without_a_notebook_and_checks_is_refused() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let lab = studio
        .create_lab(&author, "G21", "Kannada news classification", "class_model")
        .await?;

    let refused = studio.publish(&author, &lab, &cohort(), None).await?;

    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        text(&refused.body["message"]),
        "The lab bundle has no notebook.ipynb and no checks.py. Upload the missing files before publishing."
    );
    Ok(())
}

#[tokio::test]
async fn a_training_lab_reserves_the_shared_slice_for_its_class() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let batch = cohort();
    let slot = studio
        .class_slot(&author, &batch, "Y3 Batch 1", THURSDAY_TEN)
        .await?;
    let lab = studio
        .create_lab(&author, "G09", "Tiny CNN", "training_slice")
        .await?;
    studio.bundle(&author, &lab, 1).await?;

    let preview = studio
        .send(
            &author,
            Method::GET,
            &format!("/labs/{lab}/versions/1/capacity?class_slot={slot}"),
            None,
        )
        .await?;
    let published = studio.publish(&author, &lab, &batch, Some(&slot)).await?;

    assert_eq!(preview.body["state"], "reserved", "{}", preview.body);
    assert_eq!(published.status, StatusCode::CREATED, "{}", published.body);
    assert_eq!(published.body["capacity"], "reserved");
    Ok(())
}

#[tokio::test]
async fn publishing_a_training_lab_into_a_held_slot_is_refused_naming_the_class() -> TestResult {
    let studio = Studio::new().await?;
    let first = faculty();
    let second = faculty();
    let batch_one = cohort();
    let batch_two = cohort();
    let held_slot = studio
        .class_slot(&first, &batch_one, "Y3 Batch 1", THURSDAY_TEN)
        .await?;
    let same_time = studio
        .class_slot(&second, &batch_two, "Y3 Batch 2", THURSDAY_TEN)
        .await?;
    let tiny_cnn = studio
        .create_lab(&first, "G09", "Tiny CNN", "training_slice")
        .await?;
    studio.bundle(&first, &tiny_cnn, 1).await?;
    studio
        .publish(&first, &tiny_cnn, &batch_one, Some(&held_slot))
        .await?;
    let lora = studio
        .create_lab(&second, "G21", "LoRA on regional text", "training_slice")
        .await?;
    studio.bundle(&second, &lora, 1).await?;

    let preview = studio
        .send(
            &second,
            Method::GET,
            &format!("/labs/{lora}/versions/1/capacity?class_slot={same_time}"),
            None,
        )
        .await?;
    let refused = studio
        .publish(&second, &lora, &batch_two, Some(&same_time))
        .await?;

    assert_eq!(preview.body["state"], "conflict");
    assert_eq!(preview.body["conflict"]["class_name"], "Y3 Batch 1");
    assert_eq!(preview.body["conflict"]["lab_title"], "Tiny CNN");
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    assert_eq!(refused.body["code"], "capacity_conflict");
    assert_eq!(
        text(&refused.body["message"]),
        "The shared training GPU is already reserved for Y3 Batch 1 (Tiny CNN) at that time. Choose another class session, or change this lab to a shared model."
    );
    let detail = studio
        .send(&second, Method::GET, &format!("/labs/{lora}"), None)
        .await?;
    assert_eq!(
        detail.body["versions"][0]["published_at"],
        serde_json::Value::Null
    );
    Ok(())
}

#[tokio::test]
async fn a_shared_model_lab_is_ready_in_a_slot_that_holds_the_slice() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let batch_one = cohort();
    let batch_two = cohort();
    let held_slot = studio
        .class_slot(&author, &batch_one, "Y3 Batch 1", THURSDAY_TEN)
        .await?;
    let same_time = studio
        .class_slot(&author, &batch_two, "Y3 Batch 2", THURSDAY_TEN)
        .await?;
    let tiny_cnn = studio
        .create_lab(&author, "G09", "Tiny CNN", "training_slice")
        .await?;
    studio.bundle(&author, &tiny_cnn, 1).await?;
    studio
        .publish(&author, &tiny_cnn, &batch_one, Some(&held_slot))
        .await?;
    let chat_lab = studio
        .create_lab(&author, "G12", "Prompting the class model", "class_model")
        .await?;
    studio.bundle(&author, &chat_lab, 1).await?;

    let published = studio
        .publish(&author, &chat_lab, &batch_two, Some(&same_time))
        .await?;

    assert_eq!(published.status, StatusCode::CREATED, "{}", published.body);
    assert_eq!(published.body["capacity"], "ready");
    Ok(())
}

#[tokio::test]
async fn a_training_lab_without_a_class_slot_is_refused() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let lab = studio
        .create_lab(&author, "G09", "Tiny CNN", "training_slice")
        .await?;
    studio.bundle(&author, &lab, 1).await?;

    let refused = studio.publish(&author, &lab, &cohort(), None).await?;

    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.body["code"], "class_slot_required");
    Ok(())
}

#[tokio::test]
async fn a_version_is_assigned_to_a_cohort_once() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let batch = cohort();
    let lab = studio
        .create_lab(&author, "G21", "Kannada news classification", "class_model")
        .await?;
    studio.bundle(&author, &lab, 1).await?;
    studio.publish(&author, &lab, &batch, None).await?;

    let again = studio.publish(&author, &lab, &batch, None).await?;

    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.body["code"], "already_assigned");
    Ok(())
}

#[tokio::test]
async fn class_slots_list_upcoming_classes_in_time_order() -> TestResult {
    let studio = Studio::new().await?;
    let author = faculty();
    let batch = cohort();
    studio
        .class_slot(&author, &batch, "Friday lab", (4, 0))
        .await?;
    studio
        .class_slot(&author, &batch, "Thursday lab", THURSDAY_TEN)
        .await?;
    studio
        .class_slot(&author, &batch, "Last week", (-7, 0))
        .await?;

    let listed = studio
        .send(&author, Method::GET, "/class-slots", None)
        .await?;

    let names: Vec<String> = listed.body["class_slots"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|slot| text(&slot["name"]))
        .collect();
    assert_eq!(names, ["Thursday lab", "Friday lab"]);
    Ok(())
}
