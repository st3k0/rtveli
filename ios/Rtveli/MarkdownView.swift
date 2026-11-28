import RtveliKit
import SwiftUI

/// An agent's words, as Markdown. Equal text draws nothing again, so while a reply streams in
/// only the message that grows is redrawn, and within it only its last block changes.
struct MarkdownView: View, Equatable {
    let text: String
    /// Still arriving: a caret follows the last word.
    let streaming: Bool

    var body: some View {
        let blocks = markdownBlocks(text)
        VStack(alignment: .leading, spacing: 8) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { index, block in
                MarkdownBlockView(block: block, caret: streaming && index == blocks.count - 1)
            }
            if streaming, blocks.isEmpty { Text(verbatim: "▍").foregroundStyle(.secondary) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct MarkdownBlockView: View, Equatable {
    let block: MarkdownBlock
    let caret: Bool

    var body: some View {
        switch block {
        case .paragraph(let text):
            line(text)
        case .heading(let level, let text):
            line(text).font(level <= 1 ? Theme.title : Theme.strong)
                .padding(.top, 2)
        case .list(let items):
            VStack(alignment: .leading, spacing: 4) {
                ForEach(Array(items.enumerated()), id: \.offset) { index, item in
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        // A task's box in place of its marker, shown and not pressed, as on the desktop.
                        if let checked = item.checked {
                            Image(systemName: checked ? "checkmark.square.fill" : "square")
                                .foregroundStyle(.secondary)
                                .accessibilityLabel(checked ? tr("Checked") : tr("Not checked"))
                        } else {
                            Text(item.marker).foregroundStyle(.secondary).monospacedDigit()
                        }
                        line(item.text, caret: caret && index == items.count - 1)
                    }
                    .padding(.leading, CGFloat(item.depth) * 16)
                }
            }
        // Diagrams and maths are drawn once their fence has closed: the last block of a reply
        // still arriving shows as code.
        case .code("mermaid", let text) where !caret:
            DiagramBlock(source: text)
        case .code("math", let text) where !caret, .code("latex", let text) where !caret:
            MathBlock(tex: text)
        case .code(_, let text):
            CodeBlock(text: text)
        case .quote(let text):
            line(text).foregroundStyle(.secondary)
                .padding(.leading, 10)
                .overlay(alignment: .leading) { Rectangle().fill(Theme.border).frame(width: 2) }
        case .table(let header, let rows, let align):
            ScrollView(.horizontal, showsIndicators: false) {
                Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 6) {
                    GridRow {
                        ForEach(Array(header.enumerated()), id: \.offset) { k, cell in
                            line(cell).fontWeight(.semibold).gridColumnAlignment(horizontal(k < align.count ? align[k] : .leading))
                        }
                    }
                    Divider()
                    ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
                        GridRow {
                            ForEach(Array(row.enumerated()), id: \.offset) { _, cell in line(cell) }
                        }
                    }
                }
                .font(Theme.text)
                .monospacedDigit()
                .padding(10)
            }
            .boxed()
        case .rule:
            Divider()
        }
    }

    private func horizontal(_ align: MarkdownBlock.Align) -> HorizontalAlignment {
        switch align {
        case .leading: .leading
        case .center: .center
        case .trailing: .trailing
        }
    }

    @ViewBuilder private func line(_ text: String, caret: Bool? = nil) -> some View {
        let masked = maskMaths(text)
        if masked.maths.isEmpty {
            let words = Text(inlineMarkdown(text))
            caret ?? self.caret ? words + Text(verbatim: " ▍").foregroundStyle(.secondary) : words
        } else {
            MathLine(text: masked.text, maths: masked.maths, caret: caret ?? self.caret)
        }
    }
}

/// Maths is drawn by the server at 16 px to its em (`POST /api/render`), and set at KaTeX's 1.21 ×
/// the text around it: the request for `tex` at this screen's scale, and how much bigger than
/// drawn at scale 1 it's shown.
private func mathRequest(_ tex: String, display: Bool, dark: Bool, screen: CGFloat, text: CGFloat) -> (RenderRequest, CGFloat) {
    let size = text * 1.21 / 16
    return (RenderRequest(kind: .math, source: tex, display: display, dark: dark, scale: screen * size), size)
}

/// A drawing's picture, at the scale it was drawn at (the server may draw big ones smaller than
/// asked), shown `size` times bigger than at scale 1.
private func picture(_ drawing: Drawing, _ request: RenderRequest, size: CGFloat = 1) -> UIImage? {
    UIImage(data: drawing.png, scale: CGFloat(drawing.scale(asked: request)) / size)
}

/// A line holding maths: each drawn on the baseline once the server has drawn it, and its source
/// until then, or when it can't be.
private struct MathLine: View {
    /// The line, its maths replaced by `maskMaths`' placeholders.
    let text: String
    let maths: [InlineMath]
    let caret: Bool
    @Environment(WorkspaceStore.self) private var store
    @Environment(\.colorScheme) private var scheme
    @Environment(\.displayScale) private var screen
    @ScaledMetric(relativeTo: .footnote) private var textSize: CGFloat = 13
    @State private var drawn: [RenderRequest: Picture] = [:]

    /// Maths drawn, and how far down its picture its baseline is, as a fraction of its height.
    struct Picture {
        var image: UIImage
        var baseline: CGFloat

        init?(_ drawing: Drawing, _ request: RenderRequest, size: CGFloat) {
            guard let image = picture(drawing, request, size: size) else { return nil }
            self.image = image
            baseline = CGFloat(drawing.baseline ?? 1)
        }
    }

    var body: some View {
        let requests = maths.map { mathRequest($0.tex, display: $0.display, dark: scheme == .dark, screen: screen, text: textSize) }
        composed(requests)
            .task(id: requests.map(\.0)) {
                await withTaskGroup(of: (RenderRequest, CGFloat, Drawing?).self) { group in
                    for (request, size) in requests where drawn[request] == nil {
                        group.addTask { await (request, size, store.drawing(request)) }
                    }
                    for await (request, size, drawing) in group {
                        if let picture = drawing.flatMap({ Picture($0, request, size: size) }) { drawn[request] = picture }
                    }
                }
            }
    }

    private func composed(_ requests: [(RenderRequest, CGFloat)]) -> Text {
        let words = inlineMarkdown(text)
        var out = Text(verbatim: "")
        var from = words.startIndex
        var at = words.startIndex
        while at < words.endIndex {
            let next = words.characters.index(after: at)
            let scalars = words.characters[at].unicodeScalars
            if scalars.count == 1, let first = scalars.first, let k = mathIndex(first), k < maths.count {
                if from < at { out = out + Text(AttributedString(words[from..<at])) }
                out = out + piece(k, requests[k])
                from = next
            }
            at = next
        }
        if from < words.endIndex { out = out + Text(AttributedString(words[from..<words.endIndex])) }
        return caret ? out + Text(verbatim: " ▍").foregroundStyle(.secondary) : out
    }

    /// Maths `k`: its picture on the baseline (one drawn before shows at once), or its source.
    private func piece(_ k: Int, _ request: (RenderRequest, CGFloat)) -> Text {
        let known = drawn[request.0] ?? (store.drawnNow(request.0) ?? nil).flatMap { Picture($0, request.0, size: request.1) }
        guard let picture = known else { return Text(verbatim: maths[k].source) }
        return Text(Image(uiImage: picture.image)).baselineOffset(-picture.image.size.height * (1 - picture.baseline))
    }
}

/// Display maths, centred and drawn by the server; its TeX as code until then, or when it can't be.
private struct MathBlock: View {
    let tex: String
    @Environment(WorkspaceStore.self) private var store
    @Environment(\.colorScheme) private var scheme
    @Environment(\.displayScale) private var screen
    @ScaledMetric(relativeTo: .footnote) private var textSize: CGFloat = 13
    @State private var drawn: [RenderRequest: UIImage] = [:]

    var body: some View {
        let (request, size) = mathRequest(tex, display: true, dark: scheme == .dark, screen: screen, text: textSize)
        Group {
            if let image = drawn[request] ?? (store.drawnNow(request) ?? nil).flatMap({ picture($0, request, size: size) }) {
                ScrollView(.horizontal, showsIndicators: false) {
                    Image(uiImage: image).accessibilityLabel(Text(verbatim: tex))
                }
                .defaultScrollAnchor(.center)
                .frame(maxWidth: image.size.width)
                .frame(maxWidth: .infinity)
            } else {
                CodeBlock(text: tex)
            }
        }
        .task(id: request) {
            if let drawing = await store.drawing(request), let image = picture(drawing, request, size: size) { drawn[request] = image }
        }
    }
}

/// A Mermaid diagram drawn by the server, fitted to the width; a long press copies its source.
/// Its source as code until then, or when it can't be drawn.
private struct DiagramBlock: View {
    let source: String
    @Environment(WorkspaceStore.self) private var store
    @Environment(\.colorScheme) private var scheme
    @Environment(\.displayScale) private var screen
    @State private var drawn: [RenderRequest: UIImage] = [:]

    var body: some View {
        let request = RenderRequest(kind: .mermaid, source: source, dark: scheme == .dark, scale: screen)
        Group {
            if let image = drawn[request] ?? (store.drawnNow(request) ?? nil).flatMap({ picture($0, request) }) {
                Image(uiImage: image).resizable().scaledToFit()
                    .frame(maxWidth: image.size.width)
                    .accessibilityLabel(Text(verbatim: source))
                    .frame(maxWidth: .infinity)
                    .padding(10)
                    .boxed(fill: .clear)
                    .contentShape(.contextMenuPreview, RoundedRectangle(cornerRadius: Theme.rowRadius))
                    .contextMenu {
                        Button {
                            UIPasteboard.general.string = source
                        } label: {
                            Label(tr("Copy diagram source"), systemImage: "doc.on.doc")
                        }
                    }
            } else {
                CodeBlock(text: source)
            }
        }
        .task(id: request) {
            if let drawing = await store.drawing(request), let image = picture(drawing, request) { drawn[request] = image }
        }
    }
}

/// Fenced code: as it was written, scrolling sideways, with a button that copies it.
private struct CodeBlock: View {
    let text: String
    @State private var copied = false

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            Text(text).font(Theme.mono).textSelection(.enabled)
                .padding(.horizontal, 12).padding(.vertical, 10)
                .padding(.trailing, 28)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .boxed()
        .overlay(alignment: .topTrailing) {
            Button {
                UIPasteboard.general.string = text
                copied = true
                Task {
                    try? await Task.sleep(for: .seconds(1.5))
                    copied = false
                }
            } label: {
                Image(systemName: copied ? "checkmark" : "doc.on.doc").imageScale(.small)
                    .padding(8)
            }
            .foregroundStyle(.secondary)
            .accessibilityLabel(copied ? tr("Copied") : tr("Copy code"))
        }
    }
}
