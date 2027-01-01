fn main() {
    let text = std::env::args()
        .nth(1)
        .unwrap_or_default()
        .replace("\\n", "\n");
    let doc = zrzur_markdown::parse(&text);
    println!("{:#?}", doc.blocks);
}
