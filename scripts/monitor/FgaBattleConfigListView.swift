import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct FgaBattleConfigListView: View {
    @ObservedObject var coordinator: FgaAppCoordinator
    @Binding var path: [FgaRoute]

    @State private var searchText: String = ""
    @State private var filterServer: FgaGameServer? = nil
    @State private var alertMessage: String? = nil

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
                    Button("すべての設定を Android FGA JSON で書出…") { exportFgaJSON(coordinator.configs) }
                        .disabled(coordinator.configs.isEmpty)
                }
                Button {
                    createNewConfig()
                } label: {
                    Label("新規作成", systemImage: "plus")
                }
            }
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
        panel.prompt = "取込"
        guard panel.runModal() == .OK else { return }
        var total = 0
        do {
            for url in panel.urls {
                let data = try Data(contentsOf: url)
                let items = try coordinator.store.importAndroidFgaJSON(data)
                for item in items {
                    coordinator.saveBattleConfig(item)
                    total += 1
                }
            }
            alertMessage = "\(total)件の設定を Android FGA 形式から取り込みました。"
        } catch {
            alertMessage = "取込失敗: \(error.localizedDescription)"
        }
    }

    private func importLegacyYAML() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = true
        panel.directoryURL = coordinator.workspaceRoot.appendingPathComponent(".local")
        panel.allowedContentTypes = [UTType(filenameExtension: "yaml") ?? .plainText, UTType(filenameExtension: "yml") ?? .plainText]
        panel.prompt = "YAMLを取込"
        guard panel.runModal() == .OK else { return }
        var total = 0
        do {
            for url in panel.urls {
                let item = try coordinator.store.importLegacyQuestYAML(at: url)
                coordinator.saveBattleConfig(item)
                total += 1
            }
            alertMessage = "\(total)件の既存 YAML を取り込みました。"
        } catch {
            alertMessage = "YAML 取込失敗: \(error.localizedDescription)"
        }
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
            alertMessage = "\(configs.count)件の設定を書き出しました。"
        } catch {
            alertMessage = "書出失敗: \(error.localizedDescription)"
        }
    }
}
