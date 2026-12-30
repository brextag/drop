import React from "react";
import { StyleSheet, Text, TouchableOpacity, View } from "react-native";
import { Ionicons } from "@expo/vector-icons";
import { formatBytes, formatSpeed, type MobileTransferRecord } from "../protocol";
import { colors } from "../theme";

interface TransferCardProps {
  item: MobileTransferRecord;
  onShare: (uri: string, mimeType: string) => void;
  onSaveToPhotos: (uri: string) => void;
}

export const TransferCard: React.FC<TransferCardProps> = ({
  item,
  onShare,
  onSaveToPhotos,
}) => {
  const pct =
    item.totalBytes > 0
      ? Math.min(100, Math.round((item.bytesTransferred / item.totalBytes) * 100))
      : item.status === "completed"
        ? 100
        : 0;
  const active = item.status === "transferring" || item.status === "waiting_approval";

  return (
    <View style={styles.card}>
      <View style={styles.row}>
        <View
          style={[
            styles.dirBadge,
            {
              backgroundColor:
                item.direction === "receive"
                  ? "rgba(52, 211, 153, 0.14)"
                  : "rgba(56, 189, 248, 0.14)",
            },
          ]}
        >
          <Ionicons
            name={item.direction === "receive" ? "arrow-down" : "arrow-up"}
            size={18}
            color={item.direction === "receive" ? colors.emerald : colors.sky}
          />
        </View>

        <View style={{ flex: 1, minWidth: 0 }}>
          <Text style={styles.title} numberOfLines={1}>
            {item.direction === "receive" ? "From" : "To"} {item.peerAlias}
          </Text>
          <Text style={styles.meta} numberOfLines={1}>
            {item.filesCompleted}/{item.totalFiles} file{item.totalFiles === 1 ? "" : "s"} ·{" "}
            {formatBytes(item.bytesTransferred)} / {formatBytes(item.totalBytes)}
            {item.status === "transferring" && item.speedBytesPerSec > 0
              ? ` · ${formatSpeed(item.speedBytesPerSec)}`
              : ""}
          </Text>
        </View>

        {item.status === "completed" && (
          <Ionicons name="checkmark-circle" size={20} color={colors.emerald} />
        )}
        {(item.status === "failed" || item.status === "declined") && (
          <Ionicons name="close-circle" size={20} color={colors.rose} />
        )}
      </View>

      {item.status === "waiting_approval" && (
        <Text style={styles.waiting}>Waiting for device to accept…</Text>
      )}
      {item.status === "failed" && item.error ? (
        <Text style={styles.error}>{item.error}</Text>
      ) : null}

      {active && (
        <View style={styles.barTrack}>
          <View
            style={[
              styles.barFill,
              {
                width: item.status === "waiting_approval" ? "35%" : `${pct}%`,
                backgroundColor:
                  item.status === "waiting_approval" ? colors.amber : colors.sky,
              },
            ]}
          />
        </View>
      )}

      {item.status === "completed" && item.savedItems.length > 0 && (
        <View style={styles.savedList}>
          {item.savedItems.slice(0, 4).map((saved) => {
            const isMedia =
              saved.mimeType.startsWith("image/") || saved.mimeType.startsWith("video/");
            return (
              <View key={saved.uri} style={styles.savedRow}>
                <Text style={styles.savedName} numberOfLines={1}>
                  {saved.name}
                </Text>
                <View style={styles.savedActions}>
                  {isMedia && (
                    <TouchableOpacity
                      style={styles.smallBtn}
                      onPress={() => onSaveToPhotos(saved.uri)}
                    >
                      <Ionicons name="images-outline" size={14} color={colors.emerald} />
                      <Text style={[styles.smallBtnText, { color: colors.emerald }]}>Photos</Text>
                    </TouchableOpacity>
                  )}
                  <TouchableOpacity
                    style={styles.smallBtn}
                    onPress={() => onShare(saved.uri, saved.mimeType)}
                  >
                    <Ionicons name="share-outline" size={14} color={colors.sky} />
                    <Text style={styles.smallBtnText}>Save</Text>
                  </TouchableOpacity>
                </View>
              </View>
            );
          })}
        </View>
      )}
    </View>
  );
};

const styles = StyleSheet.create({
  card: {
    backgroundColor: colors.bgCard,
    borderRadius: 18,
    borderWidth: 1,
    borderColor: colors.border,
    padding: 14,
    marginBottom: 10,
  },
  row: {
    flexDirection: "row",
    alignItems: "center",
    gap: 12,
  },
  dirBadge: {
    width: 38,
    height: 38,
    borderRadius: 12,
    alignItems: "center",
    justifyContent: "center",
  },
  title: {
    fontSize: 14,
    fontWeight: "600",
    color: colors.textPrimary,
  },
  meta: {
    marginTop: 2,
    fontSize: 12,
    color: colors.textSecondary,
  },
  waiting: {
    marginTop: 8,
    fontSize: 12,
    color: colors.amber,
  },
  error: {
    marginTop: 8,
    fontSize: 12,
    color: colors.rose,
  },
  barTrack: {
    height: 6,
    borderRadius: 3,
    backgroundColor: colors.bgElevated,
    overflow: "hidden",
    marginTop: 10,
  },
  barFill: {
    height: "100%",
    borderRadius: 3,
  },
  savedList: {
    marginTop: 12,
    paddingTop: 10,
    borderTopWidth: 1,
    borderTopColor: colors.border,
    gap: 8,
  },
  savedRow: {
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "space-between",
    gap: 8,
  },
  savedName: {
    flex: 1,
    fontSize: 12,
    color: colors.textPrimary,
  },
  savedActions: {
    flexDirection: "row",
    gap: 6,
  },
  smallBtn: {
    flexDirection: "row",
    alignItems: "center",
    gap: 4,
    backgroundColor: colors.bgElevated,
    paddingHorizontal: 10,
    paddingVertical: 5,
    borderRadius: 10,
  },
  smallBtnText: {
    fontSize: 11,
    fontWeight: "600",
    color: colors.sky,
  },
});
