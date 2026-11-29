import AppKit
import SwiftUI

struct SafePreviewURL {
    let value: URL

    init?(_ raw: String?) {
        guard let raw, let url = URL(string: raw),
              url.scheme?.lowercased() == "https", let host = url.host(), !host.isEmpty,
              url.user() == nil, url.password() == nil else { return nil }
        value = url
    }
}

struct WebLinkCard: View {
    let url: URL
    let title: String

    var body: some View {
        SwiftUI.Link(destination: url) {
            HStack(spacing: 10) {
                Image(systemName: "link").foregroundStyle(Paper.accent)
                VStack(alignment: .leading, spacing: 4) {
                    Text(title.isEmpty ? url.absoluteString : title)
                        .font(Paper.Typography.callout).lineLimit(2)
                    Text(url.host() ?? url.absoluteString).font(Paper.Typography.ledgerMeta)
                        .foregroundStyle(Paper.inkSecondary).lineLimit(1)
                }
                Spacer(minLength: 10)
                Image(systemName: "arrow.up.right").font(.caption2).foregroundStyle(Paper.inkSecondary)
            }
            .padding(10)
            .frame(maxWidth: 420, alignment: .leading)
        }
        .buttonStyle(PaperHit(shape: RoundedRectangle(cornerRadius: Paper.radiusMD), fill: Paper.elevated))
    }
}
