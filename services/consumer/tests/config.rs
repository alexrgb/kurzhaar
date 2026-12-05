use kurzhaar_consumer::config::Config;

fn load(file: Option<&str>, env: &[(&str, &str)]) -> Result<Config, String> {
    Config::load(file, |k| {
        env.iter()
            .find(|(n, _)| *n == k)
            .map(|(_, v)| v.to_string())
    })
}

const MIN: &[(&str, &str)] = &[
    ("KURZHAAR_CONSUMER_QUEUE_URL", "redis://:secret@r:6379"),
    ("KURZHAAR_CONSUMER_CLICKHOUSE_URL", "http://ch:8123"),
];

// verifies: REQ-INGEST-J5R5.S1 (each sink has its own group and dead-letter stream)
#[test]
fn each_sink_has_its_own_group() {
    let raw = load(None, MIN).unwrap();
    assert_eq!(raw.group(), "kz-raw");
    assert_eq!(raw.dead_stream(), "kurzhaar:dead:raw");
    let mut env = MIN.to_vec();
    env.push(("KURZHAAR_CONSUMER_SINK", "dash"));
    let dash = load(None, &env).unwrap();
    assert_eq!(dash.group(), "kz-dash");
    assert_ne!(raw.group(), dash.group());
}

#[test]
fn environment_wins_over_the_file() {
    let mut env = MIN.to_vec();
    env.push(("KURZHAAR_CONSUMER_BATCH_SIZE", "7"));
    let c = load(Some("batch_size = 3\nsink = \"api\""), &env).unwrap();
    assert_eq!(c.batch_size, 7);
    assert_eq!(c.sink, "api");
}

#[test]
fn bad_values_stop_the_start() {
    let with = |k: &'static str, v: &'static str| {
        let mut env = MIN.to_vec();
        env.push((k, v));
        load(None, &env)
    };
    assert!(with("KURZHAAR_CONSUMER_SINK", "other").is_err());
    assert!(with("KURZHAAR_CONSUMER_MAX_UNACKED", "0").is_err());
    assert!(with("KURZHAAR_CONSUMER_BATCH_SIZE", "many").is_err());
    assert!(with("KURZHAAR_CONSUMER_LISTEN", "nowhere").is_err());
    assert!(load(None, &[]).is_err(), "the queue URL is required");
}

#[test]
fn connection_strings_never_come_from_the_file() {
    let err = load(Some("queue_url = \"redis://:pw@r\""), MIN).unwrap_err();
    assert!(err.contains("KURZHAAR_CONSUMER_QUEUE_URL"));
    assert!(!err.contains("pw"));
    let err = load(Some("clickhouse_url = \"http://u:pw@c\""), MIN).unwrap_err();
    assert!(!err.contains("pw"));
}

#[test]
fn secrets_are_hidden_in_debug_output() {
    let c = load(None, MIN).unwrap();
    let shown = format!("{c:?}");
    assert!(!shown.contains("secret"), "{shown}");
}

// verifies: REQ-INGEST-J5R5.S1 (each sink inserts into its own cluster's database; only raw inserts asynchronously)
#[test]
fn clickhouse_settings_follow_the_sink() {
    let with = |sink: &str, url: &str| {
        load(
            None,
            &[
                ("KURZHAAR_CONSUMER_QUEUE_URL", "redis://r"),
                ("KURZHAAR_CONSUMER_CLICKHOUSE_URL", url),
                ("KURZHAAR_CONSUMER_SINK", sink),
            ],
        )
        .unwrap()
        .clickhouse_settings()
        .unwrap()
    };
    let raw = with("raw", "http://alice:p%40ss%3Aword@ch:8123/ignored");
    assert_eq!(raw.url, "http://ch:8123");
    assert_eq!(raw.user.as_deref(), Some("alice"));
    assert_eq!(raw.password.as_deref(), Some("p@ss:word"));
    assert_eq!(raw.database, "kurzhaar_raw");
    assert!(raw.async_insert);
    let api = with("api", "https://ch:8443");
    assert_eq!(
        (api.database.as_str(), api.async_insert),
        ("kurzhaar_api", false)
    );
    assert_eq!(api.user, None);
    assert_eq!(
        with("dash", "http://ch:8123").database,
        "kurzhaar_dashboard"
    );
}

#[test]
fn a_bad_clickhouse_url_stops_the_start_without_quoting_it() {
    for url in ["not a url with pw", "ftp://u:pw@h/", "http://"] {
        let err = load(
            None,
            &[
                ("KURZHAAR_CONSUMER_QUEUE_URL", "redis://r"),
                ("KURZHAAR_CONSUMER_CLICKHOUSE_URL", url),
            ],
        )
        .unwrap_err();
        assert!(!err.contains("pw"), "{err}");
    }
}

// verifies: REQ-QUEUE-BMGT.S1 (kafka is accepted by the consumer with a URL; each sink has its dead-letter topic)
#[test]
fn kafka_can_be_selected() {
    let c = Config::load(None, |k| match k {
        "KURZHAAR_CONSUMER_SINK" => Some("dash".into()),
        "KURZHAAR_CONSUMER_QUEUE" => Some("kafka".into()),
        "KURZHAAR_CONSUMER_QUEUE_URL" => Some("kafka://u:hunter2@host:9092".into()),
        "KURZHAAR_CONSUMER_STORE" => Some("discard".into()),
        _ => None,
    })
    .unwrap();
    assert_eq!(c.queue_topic, "kurzhaar.events");
    assert_eq!(c.dead_topic(), "kurzhaar.dead.dash");
    assert!(!format!("{c:?}").contains("hunter2"));
}

// verifies: REQ-QUEUE-BMGT.S1 (rabbitmq is accepted by the consumer with a URL; each sink has its queues)
#[test]
fn rabbitmq_can_be_selected() {
    let c = Config::load(None, |k| match k {
        "KURZHAAR_CONSUMER_SINK" => Some("dash".into()),
        "KURZHAAR_CONSUMER_QUEUE" => Some("rabbitmq".into()),
        "KURZHAAR_CONSUMER_QUEUE_URL" => Some("amqp://u:hunter2@host:5672/%2f".into()),
        "KURZHAAR_CONSUMER_STORE" => Some("discard".into()),
        _ => None,
    })
    .unwrap();
    assert_eq!(c.rabbit_queue(), "kz.dash");
    assert_eq!(c.rabbit_dead_queue(), "kz.dead.dash");
    assert!(!format!("{c:?}").contains("hunter2"));
}
