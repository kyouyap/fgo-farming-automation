import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct FgaBattleConfigListView: View {
    @ObservedObject var coordinator: FgaAppCoordinator
    @Binding var path: [FgaRoute]

    @State private var searchText: String = ""
    @State private var filterServer: FgaGameServer? = nil
    @State private var alertMessage: String? = nil
    @State private var pendingImport: FgaImportPreview? = nil

    private var filteredConfigs: [FgaBattleConfig] {
        coordinator.configs.filter { cfg in
            if let filter = filterServer, let srv = cfg.server, srv != filter {
                return false
            }
            let q = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
            if q.isEmpty { return true }
            return cfg.name.localizedCaseInsensitiveContains(q)
                || cfg.notes.localizedCaseInsensitiveContains(q)
                || cfg.skillCommand.localizedCaseInsensitiveContains(q)
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                TextField("設定名・メモ・コマンドで検索", text: $searchText)
                    .textFieldStyle(.roundedBorder)

                Picker("サーバー", selection: $filterServer) {
                    Text("すべて").tag(FgaGameServer?.none)
                    ForEach(FgaGameServer.allCases) { srv in
                        Text(srv.label).tag(FgaGameServer?.some(srv))
                    }
                }
                .pickerStyle(.menu)
                .frame(width: 105)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 10)

            Divider()

            if filteredConfigs.isEmpty {
                VStack(spacing: 12) {
                    Image(systemName: "tray")
                        .font(.system(size: 32))
                        .foregroundColor(.secondary)
                    Text("周回設定がありません")
                        .font(.headline)
                    Text("「新規作成」または Android FGA JSON / 既存 YAML から取り込んでください。")
                        .font(.subheadline)
                        .foregroundColor(.secondary)
                    HStack(spacing: 10) {
                        Button("新規作成") { createNewConfig() }
                            .buttonStyle(.borderedProminent)
                        Button("FGA JSON を取込…") { importFgaJSON() }
                        Button("既存 .local YAML を取込…") { importLegacyYAML() }
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                List {
                    ForEach(filteredConfigs) { cfg in
                        Button {
                            path.append(.battleConfigDetail(cfg.id))
                        } label: {
                            HStack(spacing: 12) {
                                VStack(alignment: .leading, spacing: 4) {
                                    HStack(spacing: 6) {
                                        Text(cfg.name)
                                            .font(.headline)
                                            .foregroundColor(.primary)
                                        if let srv = cfg.server {
                                            Text(srv.label)
                                                .font(.caption2.bold())
                                                .padding(.horizontal, 6)
                                                .padding(.vertical, 2)
                                                .background(Capsule().fill(Color.accentColor.opacity(0.15)))
                                            let readiness = FgaServerReadiness.check(srv, workspaceRoot: coordinator.workspaceRoot)
                                            if readiness.level != .reference || !readiness.canStart {
                                                Text(readiness.badge)
                                                    .font(.caption2)
                                                    .padding(.horizontal, 5)
                                                    .padding(.vertical, 2)
                                                    .background(Capsule().fill(Color.orange.opacity(readiness.canStart ? 0.15 : 0.3)))
                                                    .help(readiness.summary)
                                            }
                                        }
                                        if cfg.party >= 1 {
                                            Text("P\(cfg.party)")
                                                .font(.caption2.monospacedDigit())
                                                .padding(.horizontal, 5)
                                                .padding(.vertical, 2)
                                                .background(Capsule().fill(Color.secondary.opacity(0.15)))
                                        }
                                    }
                                    if !cfg.skillCommand.isEmpty {
                                        Text(cfg.skillCommand)
                                            .font(.caption.monospaced())
                                            .foregroundColor(.secondary)
                                            .lineLimit(1)
                                    }
                                    if !cfg.notes.isEmpty {
                                        Text(cfg.notes)
                                            .font(.caption)
                                            .foregroundColor(.secondary)
                                            .lineLimit(1)
                                    }
                                }
                                Spacer()
                                Image(systemName: "chevron.right")
                                    .font(.caption)
                                    .foregroundColor(.secondary)
                            }
                            .padding(.vertical, 4)
                        }
                        .buttonStyle(.plain)
                        .contextMenu {
                            Button("編集") { path.append(.battleConfigDetail(cfg.id)) }
                            Button("複製") { duplicateConfig(cfg) }
                            Button("Android FGA JSON として書出…") { exportFgaJSON([cfg]) }
                            Divider()
                            Button("削除", role: .destructive) { coordinator.deleteBattleConfig(id: cfg.id) }
                        }
                    }
                }
            }
        }
        .navigationTitle("周回設定（Battle Configs）")
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                Menu("取込 / 書出") {
                    Button("Android FGA JSON (.fga / .json) を取込…") { importFgaJSON() }
                    Button("既存 .local/*.yaml を取込…") { importLegacyYAML() }
                    Divider()
                    Button("すべての設定を Android FGA 用に書出（1設定1ファイル）…") { exportAndroidFiles(coordinator.configs) }
                        .disabled(coordinator.configs.isEmpty)
                    Button("すべての設定を1ファイルに書出（Android 形式の配列・並び順を保持。Mac 用の紐付けは含まない）…") { exportFgaJSON(coordinator.configs) }
                        .disabled(coordinator.configs.isEmpty)
                }
                Button {
                    createNewConfig()
                } label: {
                    Label("新規作成", systemImage: "plus")
                }
            }
        }
        .sheet(item: $pendingImport) { preview in
            FgaImportPreviewSheet(preview: preview, onImport: { commitImport(preview) }, onCancel: { pendingImport = nil })
        }
        .alert("インポート / エクスポート", isPresented: Binding(
            get: { alertMessage != nil },
            set: { if !$0 { alertMessage = nil } }
        )) {
            Button("OK") { alertMessage = nil }
        } message: {
            Text(alertMessage ?? "")
        }
    }

    private func createNewConfig() {
        var cfg = FgaBattleConfig()
        cfg.name = "新しい周回設定"
        cfg.server = coordinator.prefs.gameServer
        coordinator.saveBattleConfig(cfg)
        path.append(.battleConfigDetail(cfg.id))
    }

    private func duplicateConfig(_ cfg: FgaBattleConfig) {
        var copy = cfg
        copy.id = UUID().uuidString
        copy.name = "\(cfg.name) (コピー)"
        coordinator.saveBattleConfig(copy)
    }

    private func importFgaJSON() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = true
        panel.allowedContentTypes = [.json, UTType(filenameExtension: "fga") ?? .data]
        panel.prompt = "確認へ進む"
        guard panel.runModal() == .OK else { return }
        previewImport(panel.urls)
    }

    private func importLegacyYAML() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = true
        panel.directoryURL = coordinator.workspaceRoot.appendingPathComponent(".local")
        panel.allowedContentTypes = [UTType(filenameExtension: "yaml") ?? .plainText, UTType(filenameExtension: "yml") ?? .plainText]
        panel.prompt = "確認へ進む"
        guard panel.runModal() == .OK else { return }
        previewImport(panel.urls)
    }

    /// Nothing is saved until the preview is confirmed.
    private func previewImport(_ urls: [URL]) {
        pendingImport = FgaConfigTransfer.preview(urls: urls, store: coordinator.store, workspaceRoot: coordinator.workspaceRoot)
    }

    /// Runs once per preview: a second press finds the preview already gone.
    private func commitImport(_ preview: FgaImportPreview) {
        guard pendingImport?.id == preview.id else { return }
        pendingImport = nil
        do {
            let added = try FgaConfigTransfer.commit(preview, store: coordinator.store)
            coordinator.reloadConfigs()
            coordinator.prefs = coordinator.store.loadPrefs()
            alertMessage = "\(added.count)件の設定を新しい設定として追加しました。既存の設定は変更していません。"
        } catch {
            alertMessage = "取込失敗（何も保存していません）: \(error.localizedDescription)"
        }
    }

    private func exportAndroidFiles(_ configs: [FgaBattleConfig]) {
        guard !configs.isEmpty else { return }
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        panel.prompt = "このフォルダに書出"
        guard panel.runModal() == .OK, let dir = panel.url else { return }
        do {
            let existing = Set((try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? [])
            let files = try coordinator.store.androidExportFiles(configs, existing: existing)
            for file in files {
                try file.data.write(to: dir.appendingPathComponent(file.name), options: .withoutOverwriting)
            }
            alertMessage = exportMessage("\(files.count)件を1設定1ファイル（.fga）で書き出しました。", configs)
        } catch {
            alertMessage = "書出失敗: \(error.localizedDescription)"
        }
    }

    private func exportMessage(_ head: String, _ configs: [FgaBattleConfig]) -> String {
        let report = FgaConfigTransfer.exportReport(configs, store: coordinator.store)
        return report.isEmpty ? head : head + "\n\nAndroid に含まれない設定:\n" + report.joined(separator: "\n")
    }

    private func exportFgaJSON(_ configs: [FgaBattleConfig]) {
        guard !configs.isEmpty else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = configs.count == 1 ? "\(configs[0].name).fga" : "fga-battle-configs.json"
        panel.prompt = "書出"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            let data = try coordinator.store.exportAndroidFgaJSON(configs)
            try data.write(to: url, options: .atomic)
            alertMessage = exportMessage("\(configs.count)件の設定を書き出しました。", configs)
        } catch {
            alertMessage = "書出失敗: \(error.localizedDescription)"
        }
    }
}

/// The import report: what each file brings, what stays behind, and what the
/// Mac still needs. Confirming adds new configs only.
struct FgaImportPreviewSheet: View {
    let preview: FgaImportPreview
    let onImport: () -> Void
    let onCancel: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("取込の確認").font(.title3.bold())
            Text(preview.summary).font(.subheadline).foregroundColor(.secondary)
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    ForEach(preview.failures, id: \.source) { failure in
                        Label("\(failure.source): \(failure.message)", systemImage: "xmark.octagon")
                            .foregroundColor(.red)
                            .font(.callout)
                    }
                    ForEach(preview.candidates) { candidate in
                        VStack(alignment: .leading, spacing: 6) {
                            HStack(spacing: 6) {
                                Text(candidate.config.name).font(.headline)
                                if let readiness = candidate.readiness {
                                    Text("\(readiness.server.label)・\(readiness.badge)")
                                        .font(.caption2.bold())
                                        .padding(.horizontal, 6)
                                        .padding(.vertical, 2)
                                        .background(Capsule().fill(Color.accentColor.opacity(0.15)))
                                }
                            }
                            Text("\(candidate.source)（\(candidate.format.label)）").font(.caption).foregroundColor(.secondary)
                            ForEach(candidate.sections) { section in
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(section.title).font(.caption.bold())
                                    ForEach(Array(section.lines.enumerated()), id: \.offset) { _, line in
                                        Text("・" + line).font(.caption).textSelection(.enabled)
                                    }
                                }
                            }
                        }
                        Divider()
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack {
                Spacer()
                Button("キャンセル", role: .cancel) { onCancel() }
                    .keyboardShortcut(.cancelAction)
                Button("取り込む") { onImport() }
                    .buttonStyle(.borderedProminent)
                    .disabled(preview.candidates.isEmpty)
            }
        }
        .padding(20)
        .frame(minWidth: 560, minHeight: 420)
    }
}

/// What has been verified for a server and what is missing, so a selectable
/// server is not taken as a supported one.
struct FgaServerReadinessView: View {
    let readiness: FgaServerReadiness

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Label(readiness.summary, systemImage: readiness.canStart ? "info.circle" : "exclamationmark.triangle")
                .font(.caption.bold())
                .foregroundColor(readiness.canStart ? .secondary : .orange)
            ForEach(Array(readiness.lines.enumerated()), id: \.offset) { _, line in
                Text(line).font(.caption).foregroundColor(.secondary).textSelection(.enabled)
            }
        }
    }
}
