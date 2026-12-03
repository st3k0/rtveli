import Foundation
import Testing
import os

@testable import RtveliKit

@Test func linksAreReadAsPeoplePasteThem() throws {
    let link = try InviteLink(parsing: "  https://rtveli.example.com/#token=ab12\n")
    #expect(link.server == "https://rtveli.example.com" && link.token == "ab12")
    #expect(link.host == "rtveli.example.com")
    #expect(link.eventsURL?.absoluteString == "wss://rtveli.example.com/api/events")
    #expect(link.text == "https://rtveli.example.com/#token=ab12")

    let local = try InviteLink(parsing: "http://127.0.0.1:7420#token=ff")
    #expect(local.server == "http://127.0.0.1:7420")
    #expect(local.eventsURL?.absoluteString == "ws://127.0.0.1:7420/api/events")

    // The app's own schemes are the same links.
    #expect(try InviteLink(parsing: "rtveli://rtveli.example.com/#token=ab12") == link)
    #expect(try InviteLink(parsing: "rtveli-http://127.0.0.1:7420/#token=ff") == local)
}

@Test(arguments: [
    "", "https://x.com", "https://x.com/#token=", "x.com/#token=ab", "https:///#token=ab", "https://x/#token=a b",
    "ftp://x.com/#token=ab", "https://x.com/#token=ab-cd",
])
func brokenLinksAreRefused(text: String) {
    #expect(throws: InviteLink.Problem.notALink) { try InviteLink(parsing: text) }
}

@Test func theTokenIsNeverPrinted() throws {
    let link = try InviteLink(parsing: "https://x.com/#token=secret")
    #expect(!"\(link)".contains("secret") && !String(reflecting: link).contains("secret"))
    #expect(link.eventsURL?.absoluteString.contains("secret") == false)
}

@Test(arguments: [
    ("https://rtveli.example.com", true), ("http://192.168.1.23:7421", true), ("http://127.0.0.1:7420", true),
    ("http://studio:7421", true), ("http://studio.local:7421", true), ("http://[fe80::1]:7421", true),
    ("http://rtveli.example.com", false), ("http://studio.tailnet.ts.net:7421", false), ("http://1.2.3:80", false),
])
func plainHttpReachesOnlyComputersNearby(server: String, reachable: Bool) throws {
    #expect(try InviteLink(parsing: server + "/#token=ab").isReachable == reachable)
}

/// A server that answers from a script, and remembers what it was asked.
final class ScriptedTransport: HTTPTransport {
    struct Answer: Sendable {
        var status = 200
        var body = Data("{}".utf8)
        var headers: [String: String] = [:]
    }

    private let state = OSAllocatedUnfairLock(initialState: (answers: [Answer](), asked: [URLRequest]()))

    init(_ answers: [Answer]) {
        state.withLock { $0.answers = answers }
    }

    var asked: [URLRequest] { state.withLock { $0.asked } }

    func send(_ request: URLRequest) async throws(APIError) -> (Data, HTTPURLResponse) {
        let answer: Answer? = state.withLock { state in
            state.asked.append(request)
            return state.answers.isEmpty ? nil : state.answers.removeFirst()
        }
        guard let answer, let url = request.url,
            let response = HTTPURLResponse(url: url, statusCode: answer.status, httpVersion: nil, headerFields: answer.headers)
        else { throw .offline }
        return (answer.body, response)
    }
}

private func client(_ answers: [ScriptedTransport.Answer]) throws -> (APIClient, ScriptedTransport) {
    let transport = ScriptedTransport(answers)
    return (APIClient(link: try InviteLink(parsing: "http://127.0.0.1:7420/#token=abc123"), transport: transport), transport)
}

@Test func requestsCarryTheTokenInAHeaderAndNeverInTheAddress() async throws {
    let (api, transport) = try client([
        .init(body: try fixture("snapshot")), .init(body: try fixture("channel_changes")), .init(body: try fixture("usage")),
    ])
    _ = try await api.state()
    _ = try await api.messages(channel: 1, seen: Seen(epoch: 17_293_822_569_102_704_642, rev: 40))
    #expect(try await api.usage(days: .month).budgets.count == 2)
    let asked = transport.asked
    #expect(asked.map(\.url?.absoluteString) == [
        "http://127.0.0.1:7420/api/state",
        "http://127.0.0.1:7420/api/channels/1?epoch=17293822569102704642&since=40",
        "http://127.0.0.1:7420/api/usage?days=30",
    ])
    for request in asked {
        #expect(request.value(forHTTPHeaderField: "Authorization") == "Bearer abc123")
        #expect(request.url?.absoluteString.contains("abc123") == false)
        #expect(request.timeoutInterval == 15)
    }
}

@Test func usageIsAskedForByItsDays() async throws {
    let (api, transport) = try client(try UsageRange.allCases.map { _ in .init(body: try fixture("usage")) })
    for range in UsageRange.allCases {
        #expect(try await api.usage(days: range).days.count == 2)
    }
    #expect(transport.asked.map(\.url?.absoluteString) == [
        "http://127.0.0.1:7420/api/usage?days=7", "http://127.0.0.1:7420/api/usage?days=30", "http://127.0.0.1:7420/api/usage?days=90",
    ])
    #expect(transport.asked.allSatisfy { $0.httpMethod == "GET" })
}

@Test func commandsArePostedAndTheirOutcomeRead() async throws {
    let (api, transport) = try client([.init(body: Data(#"{"ok": true, "outcome": {"Sent": {"to": [1]}}}"#.utf8))])
    let outcome = try await api.run(.send(channel: 1, text: "@Rusa deploy"))
    #expect(outcome == .sent(to: [1]))
    let request = try #require(transport.asked.first)
    #expect(request.httpMethod == "POST" && request.url?.path == "/api/command")
    #expect(request.value(forHTTPHeaderField: "Content-Type") == "application/json")
    let sent = try JSONSerialization.jsonObject(with: try #require(request.httpBody)) as? NSDictionary
    #expect(sent == ["command": "send", "channel": 1, "text": "@Rusa deploy"])
}

@Test func uploadsNameTheFileInTheAddress() async throws {
    let (api, transport) = try client([.init(body: Data(#"{"id": 9, "name": "a+b c.png", "size": 3, "path": "/srv/x"}"#.utf8))])
    let kept = try await api.attach(name: "a+b c.png", data: Data([1, 2, 3]))
    #expect(kept == Attachment(id: 9, name: "a+b c.png", size: 3))
    let request = try #require(transport.asked.first)
    #expect(request.url?.absoluteString == "http://127.0.0.1:7420/api/attachments?name=a%2Bb%20c.png")
    #expect(request.httpBody == Data([1, 2, 3]))
    #expect(request.value(forHTTPHeaderField: "Content-Type") == "application/octet-stream")
}

@Test func theServersOwnWordsSayWhyItRefused() async throws {
    let (api, _) = try client([
        .init(status: 400, body: Data(#"{"error": "Type a message first."}"#.utf8)),
        .init(status: 401, body: Data(#"{"error": "This link no longer works. Ask for a new one."}"#.utf8)),
        .init(status: 429, body: Data(#"{"error": "Too many requests. Try again in 7 s."}"#.utf8), headers: ["Retry-After": "7"]),
        .init(status: 502, body: Data("<html>".utf8)),
        .init(status: 200, body: Data("not json".utf8)),
    ])
    await #expect(throws: APIError.refused("Type a message first.")) { try await api.run(.send(channel: 1, text: "")) }
    await #expect(throws: APIError.unauthorized("This link no longer works. Ask for a new one.")) { try await api.state() }
    await #expect(throws: APIError.rateLimited(seconds: 7)) { try await api.state() }
    await #expect(throws: APIError.refused("HTTP 502")) { try await api.state() }
    await #expect(throws: APIError.self) { try await api.state() }
    // And with no answer at all, it's out of reach.
    await #expect(throws: APIError.offline) { try await api.state() }
}

@Test func plainHttpToTheInternetIsRefusedBeforeItIsTried() async throws {
    let transport = ScriptedTransport([.init()])
    let api = APIClient(link: try InviteLink(parsing: "http://rtveli.example.com/#token=ab"), transport: transport)
    await #expect(throws: APIError.insecureHost) { try await api.state() }
    #expect(transport.asked.isEmpty)
}

@Test func aFileIsCheckedForWithoutFetchingIt() async throws {
    let (api, transport) = try client([.init(body: Data()), .init(status: 404, body: Data())])
    #expect(try await api.attachmentExists(9))
    #expect(try await api.attachmentExists(10) == false)
    #expect(transport.asked.map(\.httpMethod) == ["HEAD", "HEAD"])
    #expect(transport.asked.map(\.url?.path) == ["/api/attachments/9", "/api/attachments/10"])
}

@Test func aChatIsExportedFromItsOwnAddress() async throws {
    let (api, transport) = try client([.init(body: Data("# harvest\n".utf8))])
    let text = try await api.exportChat(channel: 4)
    #expect(text == Data("# harvest\n".utf8))
    #expect(transport.asked.first?.url?.path == "/api/channels/4/export")
}
