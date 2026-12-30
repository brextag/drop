import React from "react";
import { StyleSheet, Text, TouchableOpacity, View } from "react-native";
import { Ionicons } from "@expo/vector-icons";
import type { PeerInfo } from "../protocol";
import { colors } from "../theme";

interface DeviceRowProps {
  peer: PeerInfo;
  hasStagedFiles: boolean;
  sending: boolean;
  onPress: (peer: PeerInfo) => void;
}

function platformIcon(peer: PeerInfo): keyof typeof Ionicons.glyphMap {
  switch (peer.platform) {
    case "macos":
      return "laptop-outline";
    case "windows":
      return "desktop-outline";
    case "linux":
      return "terminal-outline";
    case "ios":
      return "phone-portrait-outline";
    case "android":
      return "phone-portrait-outline";
    default:
      return peer.kind === "mobile" ? "phone-portrait-outline" : "desktop-outline";
  }
}

function platformColor(peer: PeerInfo): string {
  switch (peer.platform) {
    case "macos":
      return colors.sky;
    case "windows":
      return colors.indigo;
    case "android":
      return colors.emerald;
    case "ios":
      return "#67e8f9";
    default:
      return colors.sky;
  }
}

function platformLabel(peer: PeerInfo): string {
  switch (peer.platform) {
    case "macos":
      return "macOS";
    case "windows":
      return "Windows";
    case "linux":
      return "Linux";
    case "ios":
      return "iPhone · Expo Go";
    case "android":
      return "Android · Expo Go";
    default:
      return peer.kind === "mobile" ? "Mobile" : "Desktop";
  }
}

export const DeviceRow: React.FC<DeviceRowProps> = ({ peer, hasStagedFiles, sending, onPress }) => {
  const accent = platformColor(peer);
  return (
    <TouchableOpacity
      style={styles.card}
      activeOpacity={0.78}
      disabled={sending}
      onPress={() => onPress(peer)}
    >
      <View style={styles.iconWrap}>
        <Ionicons name={platformIcon(peer)} size={24} color={accent} />
        <View style={styles.onlineDot} />
      </View>

      <View style={styles.info}>
        <Text style={styles.alias} numberOfLines={1}>
          {peer.alias}
        </Text>
        <Text style={styles.meta} numberOfLines={1}>
          {platformLabel(peer)} · {peer.transport === "direct_http" ? peer.ip : "Via Wi-Fi Hub"}
        </Text>
      </View>

      <View style={[styles.sendBadge, hasStagedFiles && styles.sendBadgeActive]}>
        <Ionicons
          name="paper-plane"
          size={13}
          color={hasStagedFiles ? "#ffffff" : colors.textSecondary}
        />
        <Text style={[styles.sendText, hasStagedFiles && styles.sendTextActive]}>
          {sending ? "…" : hasStagedFiles ? "Send" : "Pick"}
        </Text>
      </View>
    </TouchableOpacity>
  );
};

const styles = StyleSheet.create({
  card: {
    flexDirection: "row",
    alignItems: "center",
    backgroundColor: colors.bgCard,
    borderRadius: 18,
    borderWidth: 1,
    borderColor: colors.border,
    padding: 14,
    marginBottom: 10,
    gap: 12,
  },
  iconWrap: {
    width: 48,
    height: 48,
    borderRadius: 14,
    backgroundColor: colors.bgElevated,
    alignItems: "center",
    justifyContent: "center",
    borderWidth: 1,
    borderColor: "rgba(255,255,255,0.06)",
  },
  onlineDot: {
    position: "absolute",
    bottom: -2,
    right: -2,
    width: 12,
    height: 12,
    borderRadius: 6,
    backgroundColor: colors.emerald,
    borderWidth: 2,
    borderColor: colors.bgCard,
  },
  info: {
    flex: 1,
    minWidth: 0,
  },
  alias: {
    fontSize: 15,
    fontWeight: "600",
    color: colors.textPrimary,
  },
  meta: {
    marginTop: 2,
    fontSize: 12,
    color: colors.textSecondary,
  },
  sendBadge: {
    flexDirection: "row",
    alignItems: "center",
    gap: 5,
    backgroundColor: colors.bgElevated,
    paddingHorizontal: 12,
    paddingVertical: 7,
    borderRadius: 12,
  },
  sendBadgeActive: {
    backgroundColor: colors.indigo,
  },
  sendText: {
    fontSize: 12,
    fontWeight: "600",
    color: colors.textSecondary,
  },
  sendTextActive: {
    color: "#ffffff",
  },
});
