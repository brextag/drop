import React from "react";
import { Modal, ScrollView, StyleSheet, Text, TouchableOpacity, View } from "react-native";
import { Ionicons } from "@expo/vector-icons";
import { formatBytes, type TransferOffer } from "../protocol";
import { colors } from "../theme";

interface IncomingOfferModalProps {
  offer: TransferOffer | null;
  onAccept: (offer: TransferOffer, asZip: boolean) => void;
  onDecline: (offer: TransferOffer) => void;
}

export const IncomingOfferModal: React.FC<IncomingOfferModalProps> = ({
  offer,
  onAccept,
  onDecline,
}) => {
  if (!offer) return null;

  const canZip = offer.hasFolders || offer.files.length > 1;
  const preview = offer.files.slice(0, 6);
  const remaining = offer.files.length - preview.length;

  return (
    <Modal visible transparent animationType="slide" onRequestClose={() => onDecline(offer)}>
      <View style={styles.backdrop}>
        <View style={styles.sheet}>
          <View style={styles.handle} />
          <View style={styles.header}>
            <View style={styles.iconBox}>
              <Ionicons
                name={offer.hasFolders ? "folder" : "document"}
                size={24}
                color={colors.sky}
              />
            </View>
            <View style={{ flex: 1 }}>
              <Text style={styles.title}>Incoming Drop</Text>
              <Text style={styles.subtitle}>
                <Text style={styles.sender}>{offer.sender.alias}</Text> wants to send{" "}
                {offer.files.length} file{offer.files.length === 1 ? "" : "s"} (
                {formatBytes(offer.totalSize)})
              </Text>
            </View>
          </View>

          <ScrollView style={styles.list} contentContainerStyle={{ gap: 6 }}>
            {preview.map((file) => (
              <View key={file.id} style={styles.fileRow}>
                <Text style={styles.fileName} numberOfLines={1}>
                  {file.relPath}
                </Text>
                <Text style={styles.fileSize}>{formatBytes(file.size)}</Text>
              </View>
            ))}
            {remaining > 0 && (
              <Text style={styles.more}>+ {remaining} more file(s)…</Text>
            )}
          </ScrollView>

          <View style={styles.actions}>
            {canZip ? (
              <TouchableOpacity
                style={styles.zipBtn}
                onPress={() => onAccept(offer, true)}
                activeOpacity={0.82}
              >
                <Ionicons name="archive-outline" size={17} color={colors.sky} />
                <Text style={styles.zipText}>Accept as Single ZIP</Text>
              </TouchableOpacity>
            ) : null}

            <View style={styles.buttonRow}>
              <TouchableOpacity
                style={styles.declineBtn}
                onPress={() => onDecline(offer)}
                activeOpacity={0.8}
              >
                <Text style={styles.declineText}>Decline</Text>
              </TouchableOpacity>
              <TouchableOpacity
                style={styles.acceptBtn}
                onPress={() => onAccept(offer, false)}
                activeOpacity={0.82}
              >
                <Text style={styles.acceptText}>
                  {canZip ? "Accept Files" : "Accept"}
                </Text>
              </TouchableOpacity>
            </View>
          </View>
        </View>
      </View>
    </Modal>
  );
};

const styles = StyleSheet.create({
  backdrop: {
    flex: 1,
    justifyContent: "flex-end",
    backgroundColor: "rgba(2, 6, 23, 0.72)",
  },
  sheet: {
    backgroundColor: "#0f172a",
    borderTopLeftRadius: 28,
    borderTopRightRadius: 28,
    padding: 20,
    paddingBottom: 32,
    borderTopWidth: 1,
    borderColor: colors.border,
  },
  handle: {
    width: 40,
    height: 4,
    borderRadius: 2,
    backgroundColor: "#334155",
    alignSelf: "center",
    marginBottom: 18,
  },
  header: {
    flexDirection: "row",
    alignItems: "center",
    gap: 12,
  },
  iconBox: {
    width: 48,
    height: 48,
    borderRadius: 16,
    backgroundColor: "rgba(56, 189, 248, 0.14)",
    alignItems: "center",
    justifyContent: "center",
    borderWidth: 1,
    borderColor: "rgba(56, 189, 248, 0.3)",
  },
  title: {
    fontSize: 18,
    fontWeight: "700",
    color: colors.textPrimary,
  },
  subtitle: {
    marginTop: 2,
    fontSize: 13,
    color: colors.textSecondary,
  },
  sender: {
    color: colors.sky,
    fontWeight: "600",
  },
  list: {
    maxHeight: 170,
    marginTop: 16,
    borderRadius: 16,
    backgroundColor: colors.bgInput,
    padding: 12,
    borderWidth: 1,
    borderColor: colors.border,
  },
  fileRow: {
    flexDirection: "row",
    justifyContent: "space-between",
    gap: 10,
  },
  fileName: {
    flex: 1,
    fontSize: 12,
    color: colors.textPrimary,
    fontWeight: "500",
  },
  fileSize: {
    fontSize: 12,
    color: colors.textMuted,
  },
  more: {
    fontSize: 12,
    color: colors.textMuted,
    marginTop: 4,
  },
  actions: {
    marginTop: 18,
    gap: 10,
  },
  zipBtn: {
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "center",
    gap: 8,
    borderRadius: 14,
    borderWidth: 1,
    borderColor: "rgba(56, 189, 248, 0.38)",
    backgroundColor: "rgba(56, 189, 248, 0.1)",
    paddingVertical: 12,
  },
  zipText: {
    color: colors.sky,
    fontSize: 14,
    fontWeight: "600",
  },
  buttonRow: {
    flexDirection: "row",
    gap: 10,
  },
  declineBtn: {
    flex: 1,
    borderRadius: 14,
    backgroundColor: colors.bgElevated,
    paddingVertical: 14,
    alignItems: "center",
  },
  declineText: {
    color: colors.textSecondary,
    fontSize: 15,
    fontWeight: "600",
  },
  acceptBtn: {
    flex: 1,
    borderRadius: 14,
    backgroundColor: colors.sky,
    paddingVertical: 14,
    alignItems: "center",
  },
  acceptText: {
    color: "#04111f",
    fontSize: 15,
    fontWeight: "700",
  },
});
