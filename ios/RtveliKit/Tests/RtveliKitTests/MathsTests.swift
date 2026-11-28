import Foundation
import Testing

@testable import RtveliKit

// rune-kit's cases (`markdown/parser/math_tests.rs` at the pinned commit), which the desktop draws
// by, so the clients find the same maths.

/// The inline maths in `src`, as written, block by block as the app shows them.
private func maths(_ src: String) -> [String] {
    markdownBlocks(src).flatMap { block -> [String] in
        let texts: [String]
        switch block {
        case .paragraph(let text), .heading(_, let text), .quote(let text): texts = [text]
        case .list(let items): texts = items.map(\.text)
        case .table(let header, let rows, _): texts = header + rows.flatMap { $0 }
        case .code, .rule: texts = []
        }
        return texts.flatMap { maskMaths($0).maths.map(\.source) }
    }
}

/// The display maths in `src`: paragraphs that are one equation, and ```math fences.
private func display(_ src: String) -> [String] {
    markdownBlocks(src).compactMap { if case .code("math", let tex) = $0 { tex } else { nil } }
}

@Test func dollarsAroundTexAreMathsAndKeepTheirSource() {
    #expect(maths("so $e^x$ grows") == ["$e^x$"])
    #expect(maths(#"where $e \approx 2.71828$ holds"#) == [#"$e \approx 2.71828$"#])
    #expect(maths(#"paren \(a+b\) and display $$x^2$$ inline"#) == [#"\(a+b\)"#, "$$x^2$$"])
    #expect(maths(#"$a\$b$ ok"#) == [#"$a\$b$"#])
    let masked = maskMaths(#"paren \(a_1\) and $$x^2$$ here"#)
    #expect(masked.text == "paren \u{E000} and \u{E001} here")
    #expect(masked.maths == [
        InlineMath(source: #"\(a_1\)"#, tex: "a_1", display: false), InlineMath(source: "$$x^2$$", tex: "x^2", display: true),
    ])
}

@Test func theSyntheticParagraphFindsItsFourEquationsAndNoPrices() {
    let src = #"Using math.exp(x) computes $e^x$, where $e \approx 2.71828$ (Euler's number). For logits $z_i$, softmax is $\frac{e^{z_i}}{\sum_j e^{z_j}}$, and costs stay at $0.60 to $12.50 with $HOME unchanged."#
    #expect(maths(src) == ["$e^x$", #"$e \approx 2.71828$"#, "$z_i$", #"$\frac{e^{z_i}}{\sum_j e^{z_j}}$"#])
}

@Test(arguments: [
    "$0.60", "$11,884.62", "$10 to $20", "costs $5 and $6.", "$HOME", "$1", "$5.00/$6.00", "$HOME/$USER", "a$x$ b", "$x$y",
    "$ x$", "$x $", "$$", "$$$x$$$", #"\$x$ and \$y\$"#,
])
func pricesShellVariablesAndLoneDollarsStayText(src: String) {
    #expect(maths(src).isEmpty)
    #expect(maskMaths(src).text == src)
}

@Test func someOfAShellLineIsMaths() {
    #expect(maths("$HOME/$USER and $x$") == ["$x$"])
}

@Test func codeSpansAndFencesHoldNoMaths() {
    #expect(maths("run `$x$` now").isEmpty)
    #expect(maths("`$a` then $b$") == ["$b$"])
    // A span can't reach into code either.
    #expect(maths("$a `b$`").isEmpty)
    #expect(maths("```\n$x$\n```\n").isEmpty)
    #expect(maths("``a ` $x$`` and $y$") == ["$y$"])
}

@Test func mathsStillArrivingStaysText() {
    #expect(maths("Using $e^x").isEmpty)
    #expect(maths(#"so \(a+b"#).isEmpty)
    #expect(maths("so $$x^2").isEmpty)
    #expect(maths("so *a $e^x").isEmpty)
    #expect(maths("so $e^x$ and *b") == ["$e^x$"])
}

@Test func severalInALineAndAroundEmphasisAndLinks() {
    #expect(maths(#"$a$ and $b$, then \(c\)"#) == ["$a$", "$b$", #"\(c\)"#])
    #expect(maths("*$a$* and **b $c$**") == ["$a$", "$c$"])
    #expect(maths("[$x$](https://a.b)") == ["$x$"])
    // Never across an emphasis's edge.
    #expect(maths("*x $a* b$").isEmpty)
    #expect(maths("_x $a_ b$").isEmpty)
    // Emphasis markers inside maths are TeX.
    #expect(maths("$a*b*c$ d") == ["$a*b*c$"])
    #expect(maths("$a_1 + b_2$ x") == ["$a_1 + b_2$"])
    #expect(maths("$a_1$ and $b_2$") == ["$a_1$", "$b_2$"])
}

@Test func headingsListsQuotesAndTablesFindMaths() {
    #expect(maths(#"# Euler $e^{i\pi}$"#) == [#"$e^{i\pi}$"#])
    #expect(maths("- one $a$\n- two $b$\n") == ["$a$", "$b$"])
    #expect(maths("> quoted $q$\n") == ["$q$"])
    #expect(maths("| a | b |\n|---|---|\n| $x$ | $y$ |\n") == ["$x$", "$y$"])
}

@Test func aParagraphThatIsOneEquationIsDisplayMaths() {
    #expect(display("$$\nx^2 + y^2\n$$\n") == ["x^2 + y^2"])
    #expect(display("before\n\n$$\na\nb\n$$\n\nafter") == ["a\nb"])
    #expect(display("\\[\n\\int_0^1 x\\,dx\n\\]\n") == [#"\int_0^1 x\,dx"#])
    #expect(display("$$x^2$$\n") == ["x^2"])
    #expect(display("```math\n\\frac{a}{b}\n```") == [#"\frac{a}{b}"#])
    // No inline maths left behind.
    #expect(maths("$$\nx^2\n$$\n").isEmpty)
    // Not closed, or with words around it: text.
    #expect(display("$$\nx^2\n").isEmpty)
    #expect(display("so $$x^2$$ here").isEmpty)
    #expect(display("$$\nx\n$$ more").isEmpty)
}

@Test func manyCodeSpansAndLongLinesKeepTheirMaths() {
    #expect(maths("It costs $5 today, `x` and $7 tomorrow, `$y$` is code, $12 later; $x^2$ is math.") == ["$x^2$"])
    var many = "Add it to your $PATH first.\n\n"
    for k in 0..<1000 { many += "- call `f_\(k)($a$)` then \\(a_\(k)\\) done.\n" }
    #expect(maths(many) == (0..<1000).map { "\\(a_\($0)\\)" })
    // A line of `\(` that never closes, a line where only a later one closes, then a closed one.
    // (A paragraph's text starts after an escape's backslash, so its first `\(` opens nothing.)
    let src = String(repeating: "\\( ", count: 1000) + "\n\n\\( \\( b \\) and \\( \\)\n\nthen \\(x\\) here"
    #expect(maths(src) == ["\\( b \\)", "\\(x\\)"])
}

@Test func aMebibyteOfOpenParensScansInOnePass() {
    let started = Date()
    #expect(mathSpans(String(repeating: "\\( ", count: (1 << 20) / 3)).isEmpty)
    #expect(Date().timeIntervalSince(started) < 30)
}

@Test func theServerDrawsAPictureOrSaysItCannot() async throws {
    let transport = ScriptedTransport([
        .init(body: Data("png".utf8), headers: ["X-Baseline": "0.7500"]), .init(status: 422, body: Data(#"{"error":"no"}"#.utf8)),
        .init(status: 503, body: Data(#"{"error":"busy"}"#.utf8)),
        .init(status: 429, body: Data(#"{"error":"slow down"}"#.utf8), headers: ["Retry-After": "7"]),
        .init(body: Data("big".utf8), headers: ["X-Scale": "1.5"]),
    ])
    let api = APIClient(link: try InviteLink(parsing: "http://127.0.0.1:7420/#token=abc123"), transport: transport)
    let request = RenderRequest(kind: .math, source: "x^2", dark: true, scale: 9)
    #expect(try await api.render(request) == Drawing(png: Data("png".utf8), baseline: 0.75))
    #expect(try await api.render(request) == nil)
    await #expect(throws: APIError.rateLimited(seconds: 1)) { try await api.render(request) }
    await #expect(throws: APIError.rateLimited(seconds: 7)) { try await api.render(request) }
    // Drawn smaller than asked: the picture is at the scale it was drawn at.
    let big = try #require(try await api.render(request))
    #expect(big.scale == 1.5 && big.scale(asked: request) == 1.5)
    #expect(Drawing(png: Data(), baseline: nil).scale(asked: request) == 4)
    let asked = transport.asked[0]
    #expect(asked.url?.path == "/api/render" && asked.httpMethod == "POST")
    let body = try #require(asked.httpBody.flatMap { try JSONSerialization.jsonObject(with: $0) as? [String: Any] })
    #expect(body["kind"] as? String == "math" && body["format"] as? String == "png" && body["scale"] as? Double == 4)
    #expect(body["dark"] as? Bool == true && body["display"] as? Bool == false && body["source"] as? String == "x^2")
}
