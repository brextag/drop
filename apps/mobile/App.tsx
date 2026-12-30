import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  Alert,
  RefreshControl,
  ScrollView,
  StyleSheet,
  Switch,
  Text,
  TextInput,
  TouchableOpacity,
  View,
} from "react-native";
import { SafeAreaProvider, SafeAreaView } from "react-native-safe-area-context";
import { StatusBar } from "expo-status-bar";
import * as DocumentPicker from "expo-document-picker";
import * as ImagePicker from "expo-image-picker";
import * as Haptics from "expo-haptics";
import { Ionicons } from "@expo/vector-icons";
import {
  formatBytes,
  makeId,
  parseQrPayload,
  type MobileTransferRecord,
  type PeerInfo,
  type StagedMobileFile,
  type TransferOffer,
} from "./src/protocol";
import { DropDiscoveryManager } from "./src/services/discovery";
import {
  loadMobileSettings,
  loadSavedHosts,
  removeSavedHost,
  saveAlias,
  saveAutoSaveMedia,
  type MobileSettings,
  type SavedHost,
} from "./src/services/identity";
import {
  downloadOfferFromHost,
  saveUriToPhotos,
  sendFilesToPeer,
  shareSavedFile,
} from "./src/services/transfer";
import { DeviceRow } from "./src/components/DeviceRow";
import { IncomingOfferModal } from "./src/components/IncomingOfferModal";
import { QrScannerModal } from "./src/components/QrScannerModal";
import { TransferCard } from "./src/components/TransferCard";
import { colors } from "./src/theme";

type Tab = "nearby" | "transfers" | "settings";

function DropMobileApp() {
  const [tab, setTab] = useState<Tab>("nearby");
  const [settings, setSettings] = useState<MobileSettings | null>(null);
  const [aliasDraft, setAliasDraft] = useState("");
  const [peers, setPeers] = useState<PeerInfo[]>([]);
  const [connectedHosts, setConnectedHosts] = useState<SavedHost[]>([]);
  const [savedHosts, setSavedHosts] = useState<SavedHost[]>([]);
  const [network, setNetwork] = useState({ connected: false, ip: "0.0.0.0", type: "UNKNOWN" });
  const [refreshing, setRefreshing] = useState(false);
  const [stagedFiles, setStagedFiles] = useState<StagedMobileFile[]>([]);
  const [transfers, setTransfers] = useState<MobileTransferRecord[]>([]);
  const [offerQueue, setOfferQueue] = useState<TransferOffer[]>([]);
  const [qrVisible, setQrVisible] = useState(false);
  const [sendingTo, setSendingTo] = useState<string | null>(null);
  const [manualHost, setManualHost] = useState("");

  const discoveryRef = useRef<DropDiscoveryManager | null>(null);

  const upsertTransfer = useCallback((record: MobileTransferRecord) => {
    setTransfers((prev) => {
      const idx = prev.findIndex((t) => t.transferId === record.transferId);
      if (idx === -1) return [record, ...prev];
      const next = [...prev];
      next[idx] = record;
      return next;
    });
  }, []);

  useEffect(() => {
    let mounted = true;
    (async () => {
      const [loadedSettings, hosts] = await Promise.all([
        loadMobileSettings(),
        loadSavedHosts(),
      ]);
      if (!mounted) return;
      setSettings(loadedSettings);
      setAliasDraft(loadedSettings.alias);
      setSavedHosts(hosts);

      const manager = new DropDiscoveryManager(loadedSettings, {
        onPeersChanged: (next) => mounted && setPeers(next),
        onConnectedHostsChanged: (next) => mounted && setConnectedHosts(next),
        onOfferReceived: (offer) => {
          void Haptics.notificationAsync(Haptics.NotificationFeedbackType.Success);
          if (mounted) {
            setOfferQueue((prev) => [...prev, offer]);
          }
        },
        onOfferCancelled: (offerId) => {
          if (mounted) {
            setOfferQueue((prev) => prev.filter((o) => o.offerId !== offerId));
          }
        },
        onNetworkChanged: (state) => mounted && setNetwork(state),
      });
      discoveryRef.current = manager;
      await manager.scanNow();
      const refreshedHosts = await loadSavedHosts();
      if (mounted) setSavedHosts(refreshedHosts);
    })();

    return () => {
      mounted = false;
      discoveryRef.current?.dispose();
    };
  }, []);

  const handleRefresh = async () => {
    setRefreshing(true);
    try {
      await discoveryRef.current?.scanNow();
      setSavedHosts(await loadSavedHosts());
    } finally {
      setRefreshing(false);
    }
  };

  const handlePickDocuments = async () => {
    const result = await DocumentPicker.getDocumentAsync({
      multiple: true,
      copyToCacheDirectory: true,
    });
    if (result.canceled) return;
    const picked: StagedMobileFile[] = result.assets.map((asset) => ({
      id: makeId(),
      uri: asset.uri,
      name: asset.name,
      size: asset.size ?? 0,
      mimeType: asset.mimeType ?? "application/octet-stream",
    }));
    setStagedFiles((prev) => [...prev, ...picked]);
  };

  const handlePickMedia = async () => {
    const result = await ImagePicker.launchImageLibraryAsync({
      mediaTypes: ["images", "videos"],
      allowsMultipleSelection: true,
      quality: 1,
    });
    if (result.canceled) return;
    const picked: StagedMobileFile[] = result.assets.map((asset, idx) => ({
      id: makeId(),
      uri: asset.uri,
      name: asset.fileName ?? `media_${Date.now()}_${idx}.${asset.type === "video" ? "mp4" : "jpg"}`,
      size: asset.fileSize ?? 0,
      mimeType: asset.mimeType ?? (asset.type === "video" ? "video/mp4" : "image/jpeg"),
    }));
    setStagedFiles((prev) => [...prev, ...picked]);
  };

  const handleSendToPeer = async (peer: PeerInfo) => {
    const manager = discoveryRef.current;
    if (!manager || !settings) return;

    let filesToSend = stagedFiles;
    if (filesToSend.length === 0) {
      const result = await DocumentPicker.getDocumentAsync({
        multiple: true,
        copyToCacheDirectory: true,
      });
      if (result.canceled) return;
      filesToSend = result.assets.map((asset) => ({
        id: makeId(),
        uri: asset.uri,
        name: asset.name,
        size: asset.size ?? 0,
        mimeType: asset.mimeType ?? "application/octet-stream",
      }));
    }

    setSendingTo(peer.id);
    setTab("transfers");
    void Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Light);
    try {
      await sendFilesToPeer({
        peer,
        files: filesToSend,
        settings,
        discovery: manager,
        onUpdate: upsertTransfer,
      });
      setStagedFiles([]);
    } finally {
      setSendingTo(null);
    }
  };

  const handleAcceptOffer = async (offer: TransferOffer, asZip: boolean) => {
    setOfferQueue((prev) => prev.filter((o) => o.offerId !== offer.offerId));
    setTab("transfers");
    if (!discoveryRef.current || !settings) return;
    await downloadOfferFromHost({
      offer,
      asZip,
      autoSaveMedia: settings.autoSaveMedia,
      discovery: discoveryRef.current,
      onUpdate: upsertTransfer,
    });
  };

  const handleDeclineOffer = (offer: TransferOffer) => {
    setOfferQueue((prev) => prev.filter((o) => o.offerId !== offer.offerId));
    discoveryRef.current?.sendWsMessage(offer.hostIp, offer.hostPort, {
      type: "offer_response",
      offerId: offer.offerId,
      accepted: false,
      reason: "Declined on mobile",
    });
  };

  const handleManualConnect = async (ip: string, port: number): Promise<boolean> => {
    const hit = await discoveryRef.current?.connectManual(ip, port);
    if (hit) {
      setSavedHosts(await loadSavedHosts());
      void Haptics.notificationAsync(Haptics.NotificationFeedbackType.Success);
      return true;
    }
    return false;
  };

  const handleSaveAlias = async () => {
    if (!settings || !aliasDraft.trim()) return;
    const trimmed = aliasDraft.trim();
    await saveAlias(trimmed);
    const updated = { ...settings, alias: trimmed };
    setSettings(updated);
    discoveryRef.current?.updateSettings(updated);
    Alert.alert("Saved", `Device name updated to "${trimmed}".`);
  };

  const activeCount = transfers.filter(
    (t) => t.status === "transferring" || t.status === "waiting_approval"
  ).length;
  const totalStagedBytes = stagedFiles.reduce((s, f) => s + f.size, 0);

  return (
    <SafeAreaView style={styles.safe}>
      <StatusBar style="light" />

      {/* Top Header */}
      <View style={styles.header}>
        <View style={styles.brandRow}>
          <View style={styles.logoBox}>
            <Ionicons name="water" size={20} color="#ffffff" />
          </View>
          <View>
            <Text style={styles.brand}>Drop</Text>
            <Text style={styles.subtitle}>
              {settings?.alias ?? "Loading…"} · {network.ip !== "0.0.0.0" ? network.ip : "No Wi-Fi"}
            </Text>
          </View>
        </View>

        <TouchableOpacity style={styles.qrBtn} onPress={() => setQrVisible(true)}>
          <Ionicons name="qr-code-outline" size={18} color={colors.sky} />
          <Text style={styles.qrText}>Pair</Text>
        </TouchableOpacity>
      </View>

      {/* Main Content */}
      {tab === "nearby" && (
        <ScrollView
          style={styles.body}
          contentContainerStyle={styles.scrollContent}
          refreshControl={
            <RefreshControl
              refreshing={refreshing}
              onRefresh={handleRefresh}
              tintColor={colors.sky}
            />
          }
        >
          {/* Wi-Fi Status Pill */}
          <View style={styles.wifiBar}>
            <View style={[styles.wifiDot, { backgroundColor: network.connected ? colors.emerald : colors.amber }]} />
            <Text style={styles.wifiText}>
              {network.connected ? `Connected (${network.type})` : "Connect to Wi-Fi to transfer"}
            </Text>
            <TouchableOpacity onPress={handleRefresh} style={styles.scanBtn}>
              <Text style={styles.scanBtnText}>{refreshing ? "Scanning…" : "Rescan"}</Text>
            </TouchableOpacity>
          </View>

          {/* Picker Actions */}
          <View style={styles.pickerRow}>
            <TouchableOpacity style={styles.primaryPick} onPress={handlePickDocuments}>
              <Ionicons name="document-attach-outline" size={18} color="#04111f" />
              <Text style={styles.primaryPickText}>Pick Files</Text>
            </TouchableOpacity>
            <TouchableOpacity style={styles.secondaryPick} onPress={handlePickMedia}>
              <Ionicons name="images-outline" size={18} color={colors.sky} />
              <Text style={styles.secondaryPickText}>Photos & Videos</Text>
            </TouchableOpacity>
          </View>

          {/* Staged Files */}
          {stagedFiles.length > 0 && (
            <View style={styles.stagedBox}>
              <View style={styles.stagedHeader}>
                <Text style={styles.stagedTitle}>
                  Ready to send ({stagedFiles.length} · {formatBytes(totalStagedBytes)})
                </Text>
                <TouchableOpacity onPress={() => setStagedFiles([])}>
                  <Text style={styles.clearLink}>Clear</Text>
                </TouchableOpacity>
              </View>
              {stagedFiles.map((f) => (
                <View key={f.id} style={styles.stagedRow}>
                  <Text style={styles.stagedName} numberOfLines={1}>
                    {f.name}
                  </Text>
                  <TouchableOpacity
                    onPress={() => setStagedFiles((prev) => prev.filter((item) => item.id !== f.id))}
                  >
                    <Ionicons name="close-circle" size={18} color={colors.textMuted} />
                  </TouchableOpacity>
                </View>
              ))}
            </View>
          )}

          {/* Nearby Devices List */}
          <Text style={styles.sectionLabel}>NEARBY DEVICES ({peers.length})</Text>
          {peers.length === 0 ? (
            <View style={styles.emptyCard}>
              <View style={styles.emptyIcon}>
                <Ionicons name="wifi" size={28} color={colors.sky} />
              </View>
              <Text style={styles.emptyTitle}>No Drop devices found yet</Text>
              <Text style={styles.emptyText}>
                Open Drop on your Windows or Mac computer on the same Wi-Fi, then pull down to
                refresh — or tap Pair to scan its QR code.
              </Text>
              <TouchableOpacity style={styles.emptyBtn} onPress={() => setQrVisible(true)}>
                <Ionicons name="qr-code-outline" size={16} color={colors.sky} />
                <Text style={styles.emptyBtnText}>Scan Computer QR Code</Text>
              </TouchableOpacity>
            </View>
          ) : (
            peers.map((peer) => (
              <DeviceRow
                key={peer.id}
                peer={peer}
                hasStagedFiles={stagedFiles.length > 0}
                sending={sendingTo === peer.id}
                onPress={handleSendToPeer}
              />
            ))
          )}
        </ScrollView>
      )}

      {tab === "transfers" && (
        <ScrollView style={styles.body} contentContainerStyle={styles.scrollContent}>
          <Text style={styles.sectionLabel}>TRANSFERS ({transfers.length})</Text>
          {transfers.length === 0 ? (
            <View style={styles.emptyCard}>
              <Ionicons name="swap-vertical" size={30} color={colors.textMuted} />
              <Text style={styles.emptyTitle}>No transfers yet</Text>
              <Text style={styles.emptyText}>
                Files and folders you send or receive on Wi-Fi will appear here with live progress.
              </Text>
            </View>
          ) : (
            transfers.map((item) => (
              <TransferCard
                key={item.transferId}
                item={item}
                onShare={(uri, mime) => void shareSavedFile(uri, mime)}
                onSaveToPhotos={async (uri) => {
                  const ok = await saveUriToPhotos(uri);
                  Alert.alert(
                    ok ? "Saved" : "Permission required",
                    ok ? "Saved to your Photos library." : "Allow Photos access to save media."
                  );
                }}
              />
            ))
          )}
        </ScrollView>
      )}

      {tab === "settings" && settings && (
        <ScrollView style={styles.body} contentContainerStyle={styles.scrollContent}>
          <Text style={styles.sectionLabel}>DEVICE</Text>
          <View style={styles.settingCard}>
            <Text style={styles.settingLabel}>Device Name</Text>
            <View style={styles.inputRow}>
              <TextInput
                style={styles.input}
                value={aliasDraft}
                onChangeText={setAliasDraft}
                placeholder="My Phone"
                placeholderTextColor={colors.textMuted}
              />
              <TouchableOpacity style={styles.saveBtn} onPress={handleSaveAlias}>
                <Text style={styles.saveBtnText}>Save</Text>
              </TouchableOpacity>
            </View>
          </View>

          <View style={[styles.settingCard, styles.switchRow]}>
            <View style={{ flex: 1 }}>
              <Text style={styles.settingLabel}>Auto-save received media</Text>
              <Text style={styles.settingHint}>Copy incoming photos & videos into Photos</Text>
            </View>
            <Switch
              value={settings.autoSaveMedia}
              onValueChange={async (val) => {
                await saveAutoSaveMedia(val);
                setSettings({ ...settings, autoSaveMedia: val });
              }}
              trackColor={{ false: "#334155", true: colors.sky }}
            />
          </View>

          <Text style={[styles.sectionLabel, { marginTop: 18 }]}>
            CONNECTED DESKTOP HUBS ({connectedHosts.length})
          </Text>
          <View style={styles.settingCard}>
            {connectedHosts.length === 0 ? (
              <Text style={styles.settingHint}>Not connected to any desktop host yet.</Text>
            ) : (
              connectedHosts.map((h) => (
                <View key={`${h.ip}:${h.port}`} style={styles.hostRow}>
                  <Text style={styles.hostText}>
                    {h.alias ?? "Drop Desktop"} ({h.ip}:{h.port})
                  </Text>
                  <Ionicons name="checkmark-circle" size={18} color={colors.emerald} />
                </View>
              ))
            )}
          </View>

          <Text style={[styles.sectionLabel, { marginTop: 18 }]}>MANUAL CONNECT</Text>
          <View style={styles.settingCard}>
            <View style={styles.inputRow}>
              <TextInput
                style={styles.input}
                value={manualHost}
                onChangeText={setManualHost}
                placeholder="192.168.1.42:53317"
                placeholderTextColor={colors.textMuted}
                autoCapitalize="none"
                autoCorrect={false}
              />
              <TouchableOpacity
                style={styles.saveBtn}
                onPress={async () => {
                  const parsed = parseQrPayload(manualHost);
                  if (!parsed) {
                    Alert.alert("Invalid address", "Enter an IP like 192.168.1.42:53317");
                    return;
                  }
                  const ok = await handleManualConnect(parsed.ip, parsed.port);
                  if (ok) {
                    setManualHost("");
                    Alert.alert("Connected", `Paired with ${parsed.ip}:${parsed.port}`);
                  } else {
                    Alert.alert("Unreachable", "Check that Drop is running on the same Wi-Fi.");
                  }
                }}
              >
                <Text style={styles.saveBtnText}>Add</Text>
              </TouchableOpacity>
            </View>
          </View>

          {savedHosts.length > 0 && (
            <>
              <Text style={[styles.sectionLabel, { marginTop: 18 }]}>SAVED HOSTS</Text>
              <View style={styles.settingCard}>
                {savedHosts.map((h) => (
                  <View key={`${h.ip}:${h.port}`} style={styles.hostRow}>
                    <Text style={styles.hostText}>
                      {h.alias ?? h.ip} · {h.ip}:{h.port}
                    </Text>
                    <TouchableOpacity
                      onPress={async () => {
                        discoveryRef.current?.disconnectHost(h.ip, h.port);
                        setSavedHosts(await removeSavedHost(h.ip, h.port));
                      }}
                    >
                      <Ionicons name="trash-outline" size={18} color={colors.rose} />
                    </TouchableOpacity>
                  </View>
                ))}
              </View>
            </>
          )}
        </ScrollView>
      )}

      {/* Bottom Tab Bar */}
      <View style={styles.tabBar}>
        <TouchableOpacity style={styles.tabItem} onPress={() => setTab("nearby")}>
          <Ionicons
            name={tab === "nearby" ? "wifi" : "wifi-outline"}
            size={22}
            color={tab === "nearby" ? colors.sky : colors.textMuted}
          />
          <Text style={[styles.tabLabel, tab === "nearby" && styles.tabLabelActive]}>Nearby</Text>
        </TouchableOpacity>

        <TouchableOpacity style={styles.tabItem} onPress={() => setTab("transfers")}>
          <View>
            <Ionicons
              name={tab === "transfers" ? "swap-vertical" : "swap-vertical-outline"}
              size={22}
              color={tab === "transfers" ? colors.sky : colors.textMuted}
            />
            {activeCount > 0 && <View style={styles.badgeDot} />}
          </View>
          <Text style={[styles.tabLabel, tab === "transfers" && styles.tabLabelActive]}>
            Transfers
          </Text>
        </TouchableOpacity>

        <TouchableOpacity style={styles.tabItem} onPress={() => setTab("settings")}>
          <Ionicons
            name={tab === "settings" ? "settings" : "settings-outline"}
            size={22}
            color={tab === "settings" ? colors.sky : colors.textMuted}
          />
          <Text style={[styles.tabLabel, tab === "settings" && styles.tabLabelActive]}>
            Settings
          </Text>
        </TouchableOpacity>
      </View>

      {/* Modals */}
      <IncomingOfferModal
        offer={offerQueue[0] ?? null}
        onAccept={handleAcceptOffer}
        onDecline={handleDeclineOffer}
      />

      <QrScannerModal
        visible={qrVisible}
        onClose={() => setQrVisible(false)}
        onConnect={handleManualConnect}
      />
    </SafeAreaView>
  );
}

export default function App() {
  return (
    <SafeAreaProvider>
      <DropMobileApp />
    </SafeAreaProvider>
  );
}

const styles = StyleSheet.create({
  safe: {
    flex: 1,
    backgroundColor: colors.bg,
  },
  header: {
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "space-between",
    paddingHorizontal: 18,
    paddingVertical: 14,
    borderBottomWidth: 1,
    borderBottomColor: colors.border,
  },
  brandRow: {
    flexDirection: "row",
    alignItems: "center",
    gap: 11,
  },
  logoBox: {
    width: 38,
    height: 38,
    borderRadius: 12,
    backgroundColor: colors.indigo,
    alignItems: "center",
    justifyContent: "center",
  },
  brand: {
    fontSize: 17,
    fontWeight: "700",
    color: colors.textPrimary,
  },
  subtitle: {
    fontSize: 12,
    color: colors.textSecondary,
  },
  qrBtn: {
    flexDirection: "row",
    alignItems: "center",
    gap: 6,
    backgroundColor: colors.bgCard,
    borderRadius: 12,
    borderWidth: 1,
    borderColor: colors.border,
    paddingHorizontal: 12,
    paddingVertical: 8,
  },
  qrText: {
    color: colors.sky,
    fontSize: 13,
    fontWeight: "600",
  },
  body: {
    flex: 1,
  },
  scrollContent: {
    padding: 18,
    paddingBottom: 32,
  },
  wifiBar: {
    flexDirection: "row",
    alignItems: "center",
    backgroundColor: colors.bgCard,
    borderRadius: 14,
    borderWidth: 1,
    borderColor: colors.border,
    paddingHorizontal: 14,
    paddingVertical: 10,
    gap: 8,
    marginBottom: 14,
  },
  wifiDot: {
    width: 8,
    height: 8,
    borderRadius: 4,
  },
  wifiText: {
    flex: 1,
    fontSize: 12,
    color: colors.textSecondary,
  },
  scanBtn: {
    paddingHorizontal: 10,
    paddingVertical: 4,
    borderRadius: 8,
    backgroundColor: colors.bgElevated,
  },
  scanBtnText: {
    color: colors.sky,
    fontSize: 12,
    fontWeight: "600",
  },
  pickerRow: {
    flexDirection: "row",
    gap: 10,
    marginBottom: 18,
  },
  primaryPick: {
    flex: 1,
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "center",
    gap: 8,
    backgroundColor: colors.sky,
    borderRadius: 14,
    paddingVertical: 13,
  },
  primaryPickText: {
    color: "#04111f",
    fontWeight: "700",
    fontSize: 14,
  },
  secondaryPick: {
    flex: 1,
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "center",
    gap: 8,
    backgroundColor: colors.bgCard,
    borderRadius: 14,
    borderWidth: 1,
    borderColor: colors.border,
    paddingVertical: 13,
  },
  secondaryPickText: {
    color: colors.textPrimary,
    fontWeight: "600",
    fontSize: 14,
  },
  stagedBox: {
    backgroundColor: "rgba(56, 189, 248, 0.08)",
    borderRadius: 16,
    borderWidth: 1,
    borderColor: "rgba(56, 189, 248, 0.35)",
    padding: 14,
    marginBottom: 18,
    gap: 8,
  },
  stagedHeader: {
    flexDirection: "row",
    justifyContent: "space-between",
    alignItems: "center",
  },
  stagedTitle: {
    fontSize: 13,
    fontWeight: "700",
    color: colors.textPrimary,
  },
  clearLink: {
    fontSize: 12,
    color: colors.sky,
    fontWeight: "600",
  },
  stagedRow: {
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "space-between",
    gap: 8,
  },
  stagedName: {
    flex: 1,
    fontSize: 12,
    color: colors.textSecondary,
  },
  sectionLabel: {
    fontSize: 11,
    fontWeight: "700",
    letterSpacing: 0.9,
    color: colors.textMuted,
    marginBottom: 10,
  },
  emptyCard: {
    backgroundColor: colors.bgCard,
    borderRadius: 22,
    borderWidth: 1,
    borderColor: colors.border,
    padding: 28,
    alignItems: "center",
    gap: 10,
  },
  emptyIcon: {
    width: 56,
    height: 56,
    borderRadius: 18,
    backgroundColor: "rgba(56, 189, 248, 0.12)",
    alignItems: "center",
    justifyContent: "center",
    marginBottom: 4,
  },
  emptyTitle: {
    fontSize: 15,
    fontWeight: "700",
    color: colors.textPrimary,
  },
  emptyText: {
    fontSize: 13,
    lineHeight: 19,
    color: colors.textSecondary,
    textAlign: "center",
  },
  emptyBtn: {
    marginTop: 6,
    flexDirection: "row",
    alignItems: "center",
    gap: 8,
    backgroundColor: "rgba(56, 189, 248, 0.12)",
    borderWidth: 1,
    borderColor: "rgba(56, 189, 248, 0.35)",
    borderRadius: 12,
    paddingHorizontal: 16,
    paddingVertical: 10,
  },
  emptyBtnText: {
    color: colors.sky,
    fontWeight: "600",
    fontSize: 13,
  },
  settingCard: {
    backgroundColor: colors.bgCard,
    borderRadius: 16,
    borderWidth: 1,
    borderColor: colors.border,
    padding: 14,
    marginBottom: 10,
    gap: 10,
  },
  switchRow: {
    flexDirection: "row",
    alignItems: "center",
    gap: 12,
  },
  settingLabel: {
    fontSize: 14,
    fontWeight: "600",
    color: colors.textPrimary,
  },
  settingHint: {
    fontSize: 12,
    color: colors.textSecondary,
    marginTop: 2,
  },
  inputRow: {
    flexDirection: "row",
    gap: 8,
  },
  input: {
    flex: 1,
    backgroundColor: colors.bgInput,
    borderRadius: 12,
    borderWidth: 1,
    borderColor: colors.border,
    paddingHorizontal: 12,
    paddingVertical: 10,
    color: colors.textPrimary,
    fontSize: 14,
  },
  saveBtn: {
    backgroundColor: colors.indigo,
    borderRadius: 12,
    paddingHorizontal: 16,
    justifyContent: "center",
  },
  saveBtnText: {
    color: "#ffffff",
    fontSize: 13,
    fontWeight: "700",
  },
  hostRow: {
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "space-between",
    paddingVertical: 4,
  },
  hostText: {
    fontSize: 13,
    color: colors.textPrimary,
  },
  tabBar: {
    flexDirection: "row",
    borderTopWidth: 1,
    borderTopColor: colors.border,
    backgroundColor: "#0a101d",
    paddingVertical: 10,
    paddingBottom: 12,
  },
  tabItem: {
    flex: 1,
    alignItems: "center",
    gap: 4,
  },
  tabLabel: {
    fontSize: 11,
    color: colors.textMuted,
    fontWeight: "500",
  },
  tabLabelActive: {
    color: colors.sky,
    fontWeight: "700",
  },
  badgeDot: {
    position: "absolute",
    top: -1,
    right: -4,
    width: 8,
    height: 8,
    borderRadius: 4,
    backgroundColor: colors.sky,
  },
});
