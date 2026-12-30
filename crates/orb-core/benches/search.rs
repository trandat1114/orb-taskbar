use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use orb_core::search::{Action, Item, ItemKind, search};

fn bench(c: &mut Criterion) {
    let items: Vec<Item> = (0..500)
        .map(|i| {
            let title = format!("Sample Application {i} Studio Code");
            Item::new(format!("app:{i}"), title, ItemKind::Installed, Action::Exit)
        })
        .collect();
    c.bench_function("search 500 apps", |b| {
        b.iter(|| search(black_box("stu co"), items.iter(), 40).len())
    });
}

criterion_group!(benches, bench);
criterion_main!(benches);
