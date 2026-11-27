//! An invoice written with the builder API: `cargo run --example invoice [out.pdf]`.
use pdfmake_core::build::*;
use pdfmake_core::{FontFiles, PdfMake};

struct Party {
    name: &'static str,
    address: [&'static str; 2],
    email: &'static str,
}

struct Item {
    sku: String,
    description: String,
    qty: u32,
    unit_price: f64,
}

fn money(x: f64) -> String {
    format!("{x:.2}")
}

fn party(p: &Party) -> Node {
    text(nodes![
        text(format!("{}\n", p.name)).bold(),
        format!("{}\n{}", p.address.join("\n"), p.email),
    ])
}

fn invoice(items: &[Item]) -> DocumentDefinition {
    let from = Party {
        name: "Example Supplier Inc",
        address: ["1 Main Road", "Shelbyville"],
        email: "billing@supplier.example",
    };
    let to = Party {
        name: "Example Customer Ltd",
        address: ["12 Harbour Street", "Springfield"],
        email: "ap@customer.example",
    };
    let tax_rate = 0.08;
    let subtotal: f64 = items.iter().map(|it| it.qty as f64 * it.unit_price).sum();
    let tax = subtotal * tax_rate;
    let muted = Color::hex(0x646464);

    DocumentDefinition::new()
        .page_size(PageSize::A4)
        .default_style(Style::new().font_size(10.0))
        .footer_fn(|p| {
            text(format!("Page {} of {}", p.current_page, p.page_count))
                .center()
                .font_size(8.0)
        })
        .content(nodes![
            columns(nodes![
                stack(nodes![
                    text("INVOICE 2026-071").font_size(18.0).bold(),
                    text("Issued 2026-07-17 · Due 2026-08-16").color(muted),
                ]),
                stack([party(&from)]).right(),
            ]),
            text("Bill to")
                .bold()
                .color(Color::hex(0x8c8c8c))
                .margin_top(12.0),
            party(&to),
            table([
                Dimension::Auto,
                Dimension::Fill,
                Dimension::Auto,
                Dimension::Auto,
                Dimension::Auto,
            ])
            .header_row(["SKU", "Description", "Qty", "Unit", "Amount"].map(|h| text(h).bold()))
            .rows(items.iter().map(|it| {
                nodes![
                    &it.sku,
                    &it.description,
                    it.qty.to_string(),
                    money(it.unit_price),
                    money(it.qty as f64 * it.unit_price),
                ]
            }))
            .align_column(2, Alignment::Right)
            .align_column(3, Alignment::Right)
            .align_column(4, Alignment::Right)
            .layout(TableLayoutSpec::light_horizontal_lines())
            .margin_top(12.0),
            table([Dimension::Fill, Dimension::Auto])
                .row(nodes!["Subtotal", money(subtotal)])
                .row(nodes![format!("Tax {}%", tax_rate * 100.0), money(tax)])
                .row(nodes![
                    text("Total").bold(),
                    text(money(subtotal + tax)).bold()
                ])
                .layout(TableLayoutSpec::no_borders())
                .right()
                .margin([0.0, 8.0, 0.0, 8.0]),
            text("Payment by bank transfer within 30 days. Thank you for your business.")
                .color(muted),
        ])
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packages/pdfmake-rs/src/fonts/Roboto"
    );
    let font = |name: &str| std::fs::read(format!("{dir}/{name}"));
    let mut pdfmake = PdfMake::new();
    pdfmake.add_font_family(
        "Roboto",
        FontFiles::new(font("Roboto-Regular.ttf")?)
            .bold(font("Roboto-Medium.ttf")?)
            .italics(font("Roboto-Italic.ttf")?)
            .bold_italics(font("Roboto-MediumItalic.ttf")?),
    );

    let items: Vec<Item> = (0..40)
        .map(|i| Item {
            sku: format!("SKU-{}", 100 + i),
            description: format!("Consulting service, work package {} of the project", i + 1),
            qty: 1 + (i % 4),
            unit_price: 19.5 * (i as f64 + 1.0),
        })
        .collect();
    let pdf = pdfmake.render(&invoice(&items))?;
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "invoice.pdf".into());
    pdf.write_to_file(&out)?;
    println!(
        "{out}: {} pages, {} bytes",
        pdf.page_count(),
        pdf.as_bytes().len()
    );
    Ok(())
}
