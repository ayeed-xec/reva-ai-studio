use std::num::NonZeroU32;
use std::str::FromStr;

use sqlx::postgres::PgConnectOptions;
use sqlx::{Connection, PgConnection};
use uuid::Uuid;

use crate::{Db, DbError, store};

const TEST_POOL_SIZE: NonZeroU32 = NonZeroU32::MIN.saturating_add(4);

pub struct TestDb {
    db: Db,
    name: String,
    admin: PgConnectOptions,
}

impl TestDb {
    pub async fn new() -> Result<Self, DbError> {
        let url = std::env::var("DATABASE_URL").map_err(|_| DbError::TestDatabaseUnset)?;
        let admin = PgConnectOptions::from_str(&url)?;
        let name = format!("studio_test_{}", Uuid::new_v4().simple());

        let mut connection = PgConnection::connect_with(&admin).await?;
        store::create_database(&mut connection, &name).await?;
        connection.close().await?;

        let db = Db::connect_with(admin.clone().database(&name), TEST_POOL_SIZE).await?;
        db.migrate().await?;
        Ok(Self { db, name, admin })
    }

    pub fn db(&self) -> &Db {
        &self.db
    }
}

impl Drop for TestDb {
    fn drop(&mut self) {
        let admin = self.admin.clone();
        let name = std::mem::take(&mut self.name);
        let cleanup = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| error.to_string())?;
            runtime
                .block_on(async {
                    let mut connection = PgConnection::connect_with(&admin).await?;
                    store::drop_database(&mut connection, &name).await
                })
                .map_err(|error| format!("could not drop test database {name}: {error}"))
        });
        match cleanup.join() {
            Ok(Ok(())) => {}
            Ok(Err(message)) => eprintln!("{message}"),
            Err(_) => eprintln!("the test database cleanup thread stopped unexpectedly"),
        }
    }
}
