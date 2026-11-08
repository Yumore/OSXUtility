import Foundation

struct SparkleAppcastItem: Sendable {
    let version: String?
    let shortVersion: String?
    let downloadURL: URL?
    let releaseNotesURL: URL?
    let webPageURL: URL?
    let minimumSystemVersion: String?
    let edSignature: String?
    let downloadLength: Int64?
}

final class SparkleAppcastParser: NSObject, XMLParserDelegate {
    private var items: [SparkleAppcastItem] = []
    private var currentItem: MutableItem?
    private var elementText = ""
    private var isInsideDeltas = false

    private struct MutableItem {
        var version: String?
        var shortVersion: String?
        var downloadURL: URL?
        var releaseNotesURL: URL?
        var webPageURL: URL?
        var minimumSystemVersion: String?
        var edSignature: String?
        var downloadLength: Int64?

        var value: SparkleAppcastItem {
            SparkleAppcastItem(
                version: version,
                shortVersion: shortVersion,
                downloadURL: downloadURL,
                releaseNotesURL: releaseNotesURL,
                webPageURL: webPageURL,
                minimumSystemVersion: minimumSystemVersion,
                edSignature: edSignature,
                downloadLength: downloadLength
            )
        }
    }

    static func parse(_ data: Data) throws -> [SparkleAppcastItem] {
        let delegate = SparkleAppcastParser()
        let parser = XMLParser(data: data)
        parser.delegate = delegate
        guard parser.parse() else {
            throw parser.parserError ?? NSError(
                domain: "OSXUtility.SparkleAppcast",
                code: 1,
                userInfo: [NSLocalizedDescriptionKey: "The update feed is not valid XML."]
            )
        }
        return delegate.items
    }

    func parser(_ parser: XMLParser, didStartElement elementName: String, namespaceURI: String?, qualifiedName qName: String?, attributes: [String: String]) {
        let name = localName(qName ?? elementName)
        elementText = ""

        if name == "deltas" {
            isInsideDeltas = true
        } else if name == "item" {
            currentItem = MutableItem()
        } else if name == "enclosure", !isInsideDeltas, var item = currentItem {
            item.downloadURL = secureURL(attribute("url", in: attributes))
            item.version = attribute("version", in: attributes) ?? item.version
            item.shortVersion = attribute("shortVersionString", in: attributes) ?? item.shortVersion
            item.edSignature = attribute("edSignature", in: attributes)
            item.downloadLength = attribute("length", in: attributes).flatMap(Int64.init)
            currentItem = item
        }
    }

    func parser(_ parser: XMLParser, foundCharacters string: String) {
        elementText += string
    }

    func parser(_ parser: XMLParser, didEndElement elementName: String, namespaceURI: String?, qualifiedName qName: String?) {
        let name = localName(qName ?? elementName)
        let value = elementText.trimmingCharacters(in: .whitespacesAndNewlines)

        if name == "deltas" {
            isInsideDeltas = false
            elementText = ""
            return
        }
        guard currentItem != nil else {
            elementText = ""
            return
        }

        switch name {
        case "version": currentItem?.version = value
        case "shortVersionString": currentItem?.shortVersion = value
        case "minimumSystemVersion": currentItem?.minimumSystemVersion = value
        case "releaseNotesLink": currentItem?.releaseNotesURL = secureURL(value)
        case "link": currentItem?.webPageURL = secureURL(value)
        case "item":
            if let currentItem { items.append(currentItem.value) }
            currentItem = nil
        default: break
        }

        elementText = ""
    }

    private func localName(_ value: String) -> String {
        value.split(separator: ":").last.map(String.init) ?? value
    }

    private func attribute(_ name: String, in attributes: [String: String]) -> String? {
        attributes.first { localName($0.key) == name }?.value
    }

    private func secureURL(_ value: String?) -> URL? {
        guard let value, let url = URL(string: value), url.scheme?.lowercased() == "https", url.host != nil else {
            return nil
        }
        return url
    }
}
