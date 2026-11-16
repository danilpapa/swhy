import SwiftUI

struct CardView: View {
    let title: String

    var body: some View {
        Text(title)
    }

    func shared() async throws {
        do {
            try await load()
        } catch CardError.empty, CardError.offline {
            retry()
        }
    }
}

#if DEBUG
@available(iOS 17, *)
#Preview {
    CardView(title: "Preview")
}
#endif
