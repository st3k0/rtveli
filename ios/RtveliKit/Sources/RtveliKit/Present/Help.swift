import Foundation

/// Help, as the other clients have it: the documentation, reporting a problem, and what's new.
/// The links are the desktop app's (`app/help.rs`), with a copy in `app.js`.
public enum Help {
    /// Where Rtveli's documentation lives.
    public static let docs = "https://github.com/st3k0/rtveli#readme"
    /// Where problems are reported: a new issue.
    public static let issues = "https://github.com/st3k0/rtveli/issues/new"

    public static var docsURL: URL? { URL(string: docs) }

    /// A new issue's address, its body saying which Rtveli and which system it's about:
    /// "Rtveli 1.2 for iPhone on iOS 18.1".
    public static func issueURL(version: String, system: String) -> URL? {
        var parts = URLComponents(string: issues)
        let app = version.isEmpty ? "Rtveli for iPhone" : "Rtveli \(version) for iPhone"
        parts?.queryItems = [URLQueryItem(name: "body", value: "\(app) on \(system)")]
        return parts?.url
    }
}
