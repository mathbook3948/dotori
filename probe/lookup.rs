
#[tokio::test]
async fn probe_lookup() {
    let local = Arc::new(Local::new(LocalModel::Korean, &std::env::temp_dir().join("probe-models")));
    local.prepare().await.expect("downloaded");
    drop(local.ready_for_query().await.expect("loaded"));
    let line = "지난번에 말한 제주도 여행 숙소는 바다가 보이는 방으로 예약했고 비행기는 아침 일찍 떠나요. ";
    let cut = |count: usize| line.chars().cycle().take(count).collect::<String>();
    let cases = [
        ("short", cut(12), cut(12)),
        ("main", cut(160), cut(60)),
        ("long", cut(700), cut(300)),
    ];
    let mut out = String::new();
    for (name, led, said) in cases {
        let mut times = Vec::new();
        for _ in 0..7 {
            let (led, said) = ([led.clone()], [said.clone()]);
            let start = Instant::now();
            let (led, said) = tokio::join!(
                local.embed(&led, Use::Query),
                local.embed(&said, Use::Query)
            );
            times.push(start.elapsed().as_millis());
            if times.len() == 1 {
                for made in [led.expect("led"), said.expect("said")] {
                    let numbers: Vec<String> = made[0].iter().map(|n| n.to_bits().to_string()).collect();
                    out.push_str(&numbers.join(" "));
                    out.push('\n');
                }
            }
        }
        times.sort();
        println!("PROBE {name}: median {} ms, longest {} ms", times[3], times[6]);
    }
    std::fs::write(std::env::var("PROBE_OUT").expect("a file"), out).expect("written");
}

#[test]
fn probe_kernels() {
    use tract_onnx::tract_core::tract_linalg::MmmDispatch;
    choose_kernels();
    let names: Vec<String> = MmmDispatch::native()
        .runnable()
        .iter()
        .map(|kernel| kernel.name().to_owned())
        .filter(|name| name.contains("i32"))
        .collect();
    println!("PROBE kernels: {names:?}");
}
