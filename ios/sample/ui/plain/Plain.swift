import SwiftUI
import UniformTypeIdentifiers

final class Heard: NSObject, UIDocumentPickerDelegate {
    static let one = Heard()
    func documentPicker(_: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        print("picked", urls)
    }
}

@MainActor func pick(_ types: [UTType], _ several: Bool) {
    let picker = UIDocumentPickerViewController(forOpeningContentTypes: types)
    picker.allowsMultipleSelection = several
    picker.delegate = Heard.one
    let scene = UIApplication.shared.connectedScenes.first as! UIWindowScene
    scene.windows.first!.rootViewController!.present(picker, animated: true)
}

@main struct Plain: App {
    var body: some Scene {
        WindowGroup {
            VStack(spacing: 30) {
                Button("Items") { pick([.item], true) }
                Button("Data") { pick([.data], false) }
                Button("Text") { pick([.plainText], false) }
            }
            .task {
                if CommandLine.arguments.contains("now") {
                    try? await Task.sleep(nanoseconds: 2_000_000_000)
                    await MainActor.run { pick([.item], true) }
                }
            }
        }
    }
}
