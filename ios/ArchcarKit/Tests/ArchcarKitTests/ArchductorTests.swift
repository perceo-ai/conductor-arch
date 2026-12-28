import Foundation
import Testing

@testable import ArchcarKit

private func decodeResponse(_ json: String) throws -> ArchcarResponse {
    try JSONDecoder().decode(ResponseEnvelope.self, from: Data(json.utf8)).payload
}

private func payload<Body: ArchcarRequestBody>(_ body: Body) throws -> [String: Any] {
    let line = try RequestEnvelope(id: "1", body: body).encodedLine()
    let object = try #require(JSONSerialization.jsonObject(with: line) as? [String: Any])
    return try #require(object["payload"] as? [String: Any])
}

// The daemon's shape, including a target kind this build has never heard of.
private let sample = """
{"id":1,"thread_id":40,"name":"Release Captain","provider":"claude","workspace":"@archductors",
"targets":[{"kind":"workspace","workspace":"remote-listener"},
{"kind":"chat","workspace":"changes-count","thread_id":13,"title":"Count parity"},
{"kind":"chat","thread_id":14},
{"kind":"repository","repository":"future"}],
"watch_paused":false,"directory":"/tmp/archductors/1","created_at":"1766400000","updated_at":"1766400000"}
"""

@Test func archductorDecodesFromDaemonJSON() throws {
    let archductor = try JSONDecoder().decode(Archductor.self, from: Data(sample.utf8))
    #expect(archductor.id == 1)
    #expect(archductor.threadID == 40)
    #expect(archductor.name == "Release Captain")
    #expect(archductor.provider == "claude")
    #expect(archductor.workspace == "@archductors")
    #expect(archductor.watchPaused == false)
    #expect(archductor.directory == "/tmp/archductors/1")
    #expect(archductor.updatedAt == "1766400000")
    #expect(archductor.targets == [
        .workspace(name: "remote-listener"),
        .chat(workspace: "changes-count", threadID: 13, title: "Count parity"),
        .chat(workspace: nil, threadID: 14, title: nil),
        .unknown(kind: "repository"),
    ])
    // The unknown kind is tolerated but not counted as watched.
    #expect(archductor.watchSummary == "watching 3")
}

@Test func pausedArchductorSaysPaused() throws {
    let json = #"{"id":2,"thread_id":5,"name":"n","provider":"codex","workspace":"@archductors","targets":[],"watch_paused":true,"created_at":"1","updated_at":"1"}"#
    let archductor = try JSONDecoder().decode(Archductor.self, from: Data(json.utf8))
    #expect(archductor.watchSummary == "paused")
    #expect(archductor.directory == nil)
}

@Test func archductorsResponseDecodes() throws {
    let line = #"{"id":"1","payload":{"type":"archductors","archductors":[\#(sample)]}}"#
    guard case .archductors(let list) = try decodeResponse(line) else {
        Issue.record("expected .archductors")
        return
    }
    #expect(list.map(\.name) == ["Release Captain"])
}

@Test func singleArchductorResponseDecodes() throws {
    let line = #"{"id":"1","payload":{"type":"archductor","archductor":\#(sample)}}"#
    guard case .archductor(let archductor) = try decodeResponse(line) else {
        Issue.record("expected .archductor")
        return
    }
    #expect(archductor.threadID == 40)
}

@Test func archductorsChangedEventDecodes() throws {
    let line = #"{"id":"e1","payload":{"type":"archductors_changed"}}"#
    let event = try JSONDecoder().decode(EventEnvelope.self, from: Data(line.utf8)).payload
    guard case .archductorsChanged = event else {
        Issue.record("expected .archductorsChanged")
        return
    }
    #expect(WorkspacesStore.invalidates(event) == false)
}

@Test func listArchductorsEncodesTypeOnly() throws {
    let body = try payload(ListArchductorsRequest())
    #expect(body["type"] as? String == "list_archductors")
    #expect(body.count == 1)
}

@Test func getArchductorEncodesID() throws {
    let body = try payload(GetArchductorRequest(id: 7))
    #expect(body["type"] as? String == "get_archductor")
    #expect(body["id"] as? Int == 7)
}

@Test func setWatchPausedEncodesIDAndFlag() throws {
    let body = try payload(SetArchductorWatchPausedRequest(id: 3, paused: true))
    #expect(body["type"] as? String == "set_archductor_watch_paused")
    #expect(body["id"] as? Int == 3)
    #expect(body["paused"] as? Bool == true)
}

@Test func createArchductorOmitsUnsetFieldsAndEncodesTargetSpecs() throws {
    let bare = try payload(CreateArchductorRequest(name: "Captain"))
    #expect(bare["type"] as? String == "create_archductor")
    #expect(bare["name"] as? String == "Captain")
    #expect(bare.count == 2)

    let full = try payload(CreateArchductorRequest(
        name: "Captain", provider: "claude",
        targets: [.workspace("remote-listener"), .chat(threadID: 13)], message: "go"))
    let targets = try #require(full["targets"] as? [[String: Any]])
    #expect(targets.count == 2)
    #expect(targets[0]["kind"] as? String == "workspace")
    #expect(targets[0]["workspace"] as? String == "remote-listener")
    #expect(targets[1]["kind"] as? String == "chat")
    #expect(targets[1]["thread_id"] as? Int == 13)
    #expect(full["provider"] as? String == "claude")
    #expect(full["message"] as? String == "go")
}

@Test func hiddenWorkspaceNamesAreRecognised() {
    #expect(Archductor.isHiddenWorkspace("@archductors"))
    #expect(!Archductor.isHiddenWorkspace("remote-listener"))
}

@Test func openDecisionsDecodeAndRepliesEncode() throws {
    let asked = sample.replacingOccurrences(
        of: "\"watch_paused\":false",
        with: "\"watch_paused\":false,\"decisions\":[{\"id\":4,\"question\":\"Merge now?\",\"options\":[\"Yes\"],\"created_at\":\"1\"}]")
    let archductor = try JSONDecoder().decode(Archductor.self, from: Data(asked.utf8))
    #expect(archductor.decisions == [ArchductorDecision(id: 4, question: "Merge now?", options: ["Yes"])])
    // A daemon that predates decisions sends none.
    #expect(try JSONDecoder().decode(Archductor.self, from: Data(sample.utf8)).decisions.isEmpty)

    let answer = try payload(ReplyToDecisionRequest(decisionID: 4, reply: .answer("Yes")))
    #expect(answer["type"] as? String == "reply_to_decision")
    #expect(answer["decision_id"] as? Int == 4)
    #expect(answer["reply"] as? [String: String] == ["kind": "answer", "text": "Yes"])
    let ignore = try payload(ReplyToDecisionRequest(decisionID: 4, reply: .ignore))
    #expect(ignore["reply"] as? [String: String] == ["kind": "ignore"])
}

@Test func anAskedDecisionNotifies() throws {
    let line = #"{"id":"e1","payload":{"type":"decision_asked","thread_id":40,"decision":{"id":4,"question":"Merge now?","created_at":"1"}}}"#
    let event = try JSONDecoder().decode(EventEnvelope.self, from: Data(line.utf8)).payload
    #expect(EventNotificationDescriptor.threadID(of: event) == 40)
    let context = NotificationContext(workspace: "Archductor", chatTitle: "Release Captain")
    let note = try #require(EventNotificationDescriptor.from(event, context: context))
    #expect(note.id == "decision-4")
    #expect(note.title == "Archductor \u{b7} Release Captain")
    #expect(note.body.hasSuffix("Merge now?"))
    #expect(WorkspacesStore.invalidates(event) == false)
}
