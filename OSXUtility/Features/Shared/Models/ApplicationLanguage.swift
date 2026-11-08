import Foundation

enum ApplicationLanguage: String, CaseIterable, Identifiable {
    case system = "system"
    case english = "en"
    case italian = "it"
    case spanish = "es"
    case french = "fr"
    case german = "de"
    case portuguese = "pt"
    case japanese = "ja"
    case korean = "ko"
    case simplifiedChinese = "zh-Hans"
    case traditionalChinese = "zh-Hant"

    var id: String { rawValue }

    var locale: Locale {
        Locale(identifier: self == .system ? Self.systemLocalization : rawValue)
    }

    var nativeName: String {
        switch self {
        case .system: "Follow System"
        case .english: "English"
        case .italian: "Italiano"
        case .spanish: "Español"
        case .french: "Français"
        case .german: "Deutsch"
        case .portuguese: "Português"
        case .japanese: "日本語"
        case .korean: "한국어"
        case .simplifiedChinese: "简体中文"
        case .traditionalChinese: "繁體中文"
        }
    }

    static func locale(for selection: String) -> Locale {
        (Self(rawValue: selection) ?? .system).locale
    }

    static func localizedString(_ key: String) -> String {
        let localization = selectedLocalization
        let translations = stringsByLocalization[localization] ?? englishStrings
        let formattedTranslations = formattedStringsByLocalization[localization] ?? formattedEnglishStrings
        if let translated = translations[key], translated != key {
            return localizedFormattedValue(for: key, using: formattedTranslations) ?? translated
        }
        if let english = englishStrings[key], english != key {
            return localizedFormattedValue(for: key, using: formattedEnglishStrings) ?? english
        }
        return key
    }

    private static var selectedLocalization: String {
        let selectedLanguage = UserDefaults.standard.string(forKey: "applicationLanguage") ?? Self.system.rawValue
        guard selectedLanguage == Self.system.rawValue else { return selectedLanguage }
        return systemLocalization
    }

    private static var systemLocalization: String {
        Bundle.main.preferredLocalizations.first
            ?? Bundle.preferredLocalizations(
                from: Bundle.main.localizations,
                forPreferences: Locale.preferredLanguages
            ).first
            ?? Bundle.main.developmentLocalization
            ?? "en"
    }

    private static let simplifiedChineseStrings: [String: String] = {
        loadStrings(for: Self.simplifiedChinese.rawValue)
    }()

    private static let englishStrings: [String: String] = {
        loadStrings(for: Self.english.rawValue)
    }()

    private static let stringsByLocalization: [String: [String: String]] = {
        Dictionary(uniqueKeysWithValues: supportedLanguages.map { ($0.rawValue, loadStrings(for: $0.rawValue)) })
    }()

    private static let supportedLanguages: [ApplicationLanguage] = [
        .english, .italian, .spanish, .french, .german, .portuguese, .japanese,
        .korean, .simplifiedChinese, .traditionalChinese
    ]

    private static let formattedStringsByLocalization: [String: [(template: String, translation: String)]] = {
        Dictionary(uniqueKeysWithValues: stringsByLocalization.map { localization, strings in
            let formatted = strings
                .filter { !formatMatches(in: $0.key).isEmpty }
                .map { (template: $0.key, translation: $0.value) }
                .sorted { $0.template.count > $1.template.count }
            return (localization, formatted)
        })
    }()

    private static func loadStrings(for localization: String) -> [String: String] {
        guard let localizationPath = Bundle.main.path(forResource: localization, ofType: "lproj"),
              let stringsPath = Bundle(path: localizationPath)?.path(forResource: "Localizable", ofType: "strings"),
              let data = try? Data(contentsOf: URL(fileURLWithPath: stringsPath)),
              let propertyList = try? PropertyListSerialization.propertyList(from: data, format: nil),
              let strings = propertyList as? [String: String] else {
            return [:]
        }
        return strings
    }

    private static let formattedChineseStrings: [(template: String, translation: String)] = {
        simplifiedChineseStrings
            .filter { !formatMatches(in: $0.key).isEmpty }
            .map { (template: $0.key, translation: $0.value) }
            .sorted { $0.template.count > $1.template.count }
    }()

    private static let formattedEnglishStrings: [(template: String, translation: String)] = {
        englishStrings
            .filter { !formatMatches(in: $0.key).isEmpty }
            .map { (template: $0.key, translation: $0.value) }
            .sorted { $0.template.count > $1.template.count }
    }()

    private static func localizedFormattedValue(
        for value: String,
        using formattedStrings: [(template: String, translation: String)]
    ) -> String? {
        for (template, translation) in formattedStrings {
            let sourceMatches = formatMatches(in: template)
            guard !sourceMatches.isEmpty,
                  template.replacingOccurrences(of: "%", with: "").contains(where: { !$0.isWhitespace }),
                  let captures = match(value, against: template, placeholders: sourceMatches),
                  let translated = replacingFormatValues(in: translation, with: captures) else {
                continue
            }
            return translated
        }
        return nil
    }

    private static func match(_ value: String, against template: String, placeholders: [String]) -> [String]? {
        let tokenExpression = try? NSRegularExpression(pattern: "%(?:\\.\\d+)?(?:lld|llu|ld|lu|d|f|@)")
        guard let tokenExpression else { return nil }
        let runtimeTemplate = template.replacingOccurrences(of: "%%", with: "%")
        let nsTemplate = runtimeTemplate as NSString
        let matches = tokenExpression.matches(in: runtimeTemplate, range: NSRange(location: 0, length: nsTemplate.length))
        guard matches.count == placeholders.count else { return nil }

        var pattern = "^"
        var cursor = 0
        for token in matches {
            let literalRange = NSRange(location: cursor, length: token.range.location - cursor)
            pattern += NSRegularExpression.escapedPattern(for: nsTemplate.substring(with: literalRange))
            let placeholder = nsTemplate.substring(with: token.range)
            pattern += placeholder.hasSuffix("@") ? "(.+?)" : "(-?\\d+(?:\\.\\d+)?)"
            cursor = NSMaxRange(token.range)
        }
        pattern += NSRegularExpression.escapedPattern(for: nsTemplate.substring(from: cursor)) + "$"

        guard let expression = try? NSRegularExpression(pattern: pattern),
              let result = expression.firstMatch(in: value, range: NSRange(value.startIndex..<value.endIndex, in: value)),
              result.numberOfRanges == placeholders.count + 1 else { return nil }
        let nsValue = value as NSString
        return (1..<result.numberOfRanges).map { nsValue.substring(with: result.range(at: $0)) }
    }

    private static func formatMatches(in template: String) -> [String] {
        guard let expression = try? NSRegularExpression(pattern: "%(?:\\.\\d+)?(?:lld|llu|ld|lu|d|f|@)") else { return [] }
        return expression.matches(in: template, range: NSRange(template.startIndex..<template.endIndex, in: template)).map {
            (template as NSString).substring(with: $0.range)
        }
    }

    private static func replacingFormatValues(in template: String, with values: [String]) -> String? {
        let placeholders = formatMatches(in: template)
        guard placeholders.count == values.count,
              let expression = try? NSRegularExpression(pattern: "%(?:\\.\\d+)?(?:lld|llu|ld|lu|d|f|@)") else { return nil }
        let result = NSMutableString(string: template)
        let matches = expression.matches(in: template, range: NSRange(template.startIndex..<template.endIndex, in: template))
        for (match, value) in zip(matches.reversed(), values.reversed()) {
            result.replaceCharacters(in: match.range, with: value)
        }
        return (result as String).replacingOccurrences(of: "%%", with: "%")
    }
}
