import Foundation
import SQLite3

/// Keeps a local FTS5 index of the Homebrew Cask catalog for ranked prefix search.
final class HomebrewCaskSearchIndex: @unchecked Sendable {
    static let shared = HomebrewCaskSearchIndex()

    private static let transient = unsafeBitCast(-1, to: sqlite3_destructor_type.self)
    private let lock = NSLock()

    private init() {}

    func matchingTokens(query: String, releases: [HomebrewCaskRelease], limit: Int) -> [String]? {
        let terms = Self.searchTerms(query)
        guard !terms.isEmpty else { return [] }

        lock.lock()
        defer { lock.unlock() }

        guard let databaseURL = Self.databaseURL else { return nil }
        do {
            try FileManager.default.createDirectory(
                at: databaseURL.deletingLastPathComponent(),
                withIntermediateDirectories: true
            )
        } catch {
            return nil
        }

        var database: OpaquePointer?
        guard sqlite3_open_v2(
            databaseURL.path,
            &database,
            SQLITE_OPEN_CREATE | SQLITE_OPEN_READWRITE | SQLITE_OPEN_FULLMUTEX,
            nil
        ) == SQLITE_OK, let database else {
            if let database { sqlite3_close(database) }
            return nil
        }
        defer { sqlite3_close(database) }
        sqlite3_busy_timeout(database, 5_000)

        guard Self.execute(
            "CREATE TABLE IF NOT EXISTS index_metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL); " +
            "CREATE VIRTUAL TABLE IF NOT EXISTS cask_fts USING fts5(token UNINDEXED, name, description, metadata, tokenize='unicode61 remove_diacritics 2');",
            on: database
        ) else {
            return nil
        }

        let fingerprint = Self.fingerprint(releases)
        guard let currentFingerprint = Self.metadataValue(for: "catalog_fingerprint", in: database) else {
            guard Self.rebuild(releases, fingerprint: fingerprint, in: database) else { return nil }
            return Self.query(terms, exactQuery: query, limit: limit, in: database)
        }

        if currentFingerprint != fingerprint,
           !Self.rebuild(releases, fingerprint: fingerprint, in: database) {
            return nil
        }
        return Self.query(terms, exactQuery: query, limit: limit, in: database)
    }

    private static func query(_ terms: [String], exactQuery: String, limit: Int, in database: OpaquePointer) -> [String]? {
        let matchExpression = terms.map { "\"\($0.replacingOccurrences(of: "\"", with: "\"\""))\"*" }
            .joined(separator: " AND ")
        let sql = "SELECT token FROM cask_fts WHERE cask_fts MATCH ? " +
            "ORDER BY CASE WHEN token = ? THEN -100.0 ELSE bm25(cask_fts, 0.0, 4.0, 1.0, 2.0) END, " +
            "bm25(cask_fts, 0.0, 4.0, 1.0, 2.0) LIMIT ?;"
        var statement: OpaquePointer?
        guard sqlite3_prepare_v2(database, sql, -1, &statement, nil) == SQLITE_OK,
              let statement else { return nil }
        defer { sqlite3_finalize(statement) }

        _ = matchExpression.withCString { sqlite3_bind_text(statement, 1, $0, -1, transient) }
        exactQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            .withCString { _ = sqlite3_bind_text(statement, 2, $0, -1, transient) }
        sqlite3_bind_int(statement, 3, Int32(max(1, min(limit, 500))))

        var tokens: [String] = []
        var stepResult = sqlite3_step(statement)
        while stepResult == SQLITE_ROW {
            if let value = sqlite3_column_text(statement, 0) {
                tokens.append(String(cString: value))
            }
            stepResult = sqlite3_step(statement)
        }
        guard stepResult == SQLITE_DONE else { return nil }
        return tokens
    }

    private static func rebuild(_ releases: [HomebrewCaskRelease], fingerprint: String, in database: OpaquePointer) -> Bool {
        guard execute("BEGIN IMMEDIATE; DELETE FROM cask_fts;", on: database) else { return false }
        let sql = "INSERT INTO cask_fts (token, name, description, metadata) VALUES (?, ?, ?, ?);"
        var statement: OpaquePointer?
        guard sqlite3_prepare_v2(database, sql, -1, &statement, nil) == SQLITE_OK,
              let statement else {
            _ = execute("ROLLBACK;", on: database)
            return false
        }
        defer { sqlite3_finalize(statement) }

        for release in releases {
            sqlite3_reset(statement)
            sqlite3_clear_bindings(statement)
            let metadata = ([release.token] + release.appFilenames.sorted() + release.bundleIdentifiers.sorted())
                .joined(separator: " ")
            guard bind(release.token, to: 1, in: statement),
                  bind(release.name, to: 2, in: statement),
                  bind(release.description, to: 3, in: statement),
                  bind(metadata, to: 4, in: statement),
                  sqlite3_step(statement) == SQLITE_DONE else {
                _ = execute("ROLLBACK;", on: database)
                return false
            }
        }

        var metadataStatement: OpaquePointer?
        let metadataSQL = "INSERT INTO index_metadata (key, value) VALUES ('catalog_fingerprint', ?) " +
            "ON CONFLICT(key) DO UPDATE SET value = excluded.value;"
        guard sqlite3_prepare_v2(database, metadataSQL, -1, &metadataStatement, nil) == SQLITE_OK,
              let metadataStatement else {
            _ = execute("ROLLBACK;", on: database)
            return false
        }
        defer { sqlite3_finalize(metadataStatement) }
        guard bind(fingerprint, to: 1, in: metadataStatement),
              sqlite3_step(metadataStatement) == SQLITE_DONE,
              execute("COMMIT;", on: database) else {
            _ = execute("ROLLBACK;", on: database)
            return false
        }
        return true
    }

    private static func bind(_ value: String, to index: Int32, in statement: OpaquePointer) -> Bool {
        value.withCString { sqlite3_bind_text(statement, index, $0, -1, transient) == SQLITE_OK }
    }

    private static func execute(_ sql: String, on database: OpaquePointer) -> Bool {
        sqlite3_exec(database, sql, nil, nil, nil) == SQLITE_OK
    }

    private static func metadataValue(for key: String, in database: OpaquePointer) -> String? {
        var statement: OpaquePointer?
        guard sqlite3_prepare_v2(database, "SELECT value FROM index_metadata WHERE key = ?;", -1, &statement, nil) == SQLITE_OK,
              let statement else { return nil }
        defer { sqlite3_finalize(statement) }
        _ = key.withCString { sqlite3_bind_text(statement, 1, $0, -1, transient) }
        guard sqlite3_step(statement) == SQLITE_ROW,
              let value = sqlite3_column_text(statement, 0) else { return nil }
        return String(cString: value)
    }

    private static func searchTerms(_ query: String) -> [String] {
        let folded = query.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: .current)
        let allowed = CharacterSet.alphanumerics
        return folded.components(separatedBy: allowed.inverted)
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
    }

    private static func fingerprint(_ releases: [HomebrewCaskRelease]) -> String {
        var hash: UInt64 = 14_695_981_039_346_656_037
        for release in releases {
            let row = ([release.token, release.name, release.description, release.version]
                + release.appFilenames.sorted()
                + release.bundleIdentifiers.sorted())
                .joined(separator: "\u{0}") + "\n"
            for byte in row.utf8 {
                hash ^= UInt64(byte)
                hash &*= 1_099_511_628_211
            }
        }
        return String(hash, radix: 16)
    }

    private static var databaseURL: URL? {
        FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first?
            .appendingPathComponent("com.yumore.OSXUtility", isDirectory: true)
            .appendingPathComponent("homebrew-cask-search.sqlite3")
    }
}
