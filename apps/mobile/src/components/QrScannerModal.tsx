import React, { useState } from "react";
import {
  Modal,
  StyleSheet,
  Text,
  TextInput,
  TouchableOpacity,
  View,
  KeyboardAvoidingView,
  Platform,
} from "react-native";
import { CameraView, useCameraPermissions } from "expo-camera";
import { Ionicons } from "@expo/vector-icons";
import { parseQrPayload } from "../protocol";
import { colors } from "../theme";

interface QrScannerModalProps {
  visible: boolean;
  onClose: () => void;
  onConnect: (ip: string, port: number) => Promise<boolean>;
}

export const QrScannerModal: React.FC<QrScannerModalProps> = ({
  visible,
  onClose,
  onConnect,
}) => {
  const [permission, requestPermission] = useCameraPermissions();
  const [manualInput, setManualInput] = useState("");
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [connecting, setConnecting] = useState(false);
  const [locked, setLocked] = useState(false);

  const attemptConnect = async (raw: string) => {
    const parsed = parseQrPayload(raw);
    if (!parsed) {
      setStatusMsg("Invalid QR code or IP address. Example: 192.168.1.42:53317");
      return;
    }
    setConnecting(true);
    setStatusMsg(`Connecting to ${parsed.ip}:${parsed.port}…`);
    const ok = await onConnect(parsed.ip, parsed.port);
    setConnecting(false);
    if (ok) {
      setManualInput("");
      setStatusMsg(null);
      setLocked(false);
      onClose();
    } else {
      setStatusMsg(`Could not reach Drop at ${parsed.ip}:${parsed.port}. Check same Wi-Fi.`);
      setTimeout(() => setLocked(false), 1800);
    }
  };

  return (
    <Modal visible={visible} animationType="slide" onRequestClose={onClose}>
      <KeyboardAvoidingView
        style={styles.container}
        behavior={Platform.OS === "ios" ? "padding" : undefined}
      >
        <View style={styles.header}>
          <Text style={styles.title}>Pair with Computer</Text>
          <TouchableOpacity onPress={onClose} style={styles.closeBtn}>
            <Ionicons name="close" size={22} color={colors.textPrimary} />
          </TouchableOpacity>
        </View>

        <Text style={styles.subtitle}>
          Scan the QR code shown inside Drop on your Windows or Mac computer, or enter its local
          IP address below.
        </Text>

        <View style={styles.cameraWrap}>
          {permission?.granted ? (
            <CameraView
              style={StyleSheet.absoluteFill}
              facing="back"
              barcodeScannerSettings={{ barcodeTypes: ["qr"] }}
              onBarcodeScanned={({ data }) => {
                if (locked || connecting) return;
                setLocked(true);
                void attemptConnect(data);
              }}
            />
          ) : (
            <View style={styles.permBox}>
              <Ionicons name="camera-outline" size={36} color={colors.sky} />
              <Text style={styles.permText}>Camera permission needed to scan QR codes</Text>
              <TouchableOpacity style={styles.permBtn} onPress={requestPermission}>
                <Text style={styles.permBtnText}>Allow Camera</Text>
              </TouchableOpacity>
            </View>
          )}
          <View pointerEvents="none" style={styles.frame} />
        </View>

        <View style={styles.manualWrap}>
          <Text style={styles.manualLabel}>Or connect manually by IP</Text>
          <View style={styles.inputRow}>
            <TextInput
              style={styles.input}
              placeholder="192.168.1.42:53317"
              placeholderTextColor={colors.textMuted}
              value={manualInput}
              onChangeText={setManualInput}
              autoCapitalize="none"
              autoCorrect={false}
              keyboardType="numbers-and-punctuation"
            />
            <TouchableOpacity
              style={[styles.connectBtn, (!manualInput.trim() || connecting) && { opacity: 0.5 }]}
              disabled={!manualInput.trim() || connecting}
              onPress={() => void attemptConnect(manualInput)}
            >
              <Text style={styles.connectText}>{connecting ? "…" : "Connect"}</Text>
            </TouchableOpacity>
          </View>
          {statusMsg ? <Text style={styles.status}>{statusMsg}</Text> : null}
        </View>
      </KeyboardAvoidingView>
    </Modal>
  );
};

const styles = StyleSheet.create({
  container: {
    flex: 1,
    backgroundColor: colors.bg,
    padding: 20,
    paddingTop: 56,
  },
  header: {
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "space-between",
  },
  title: {
    fontSize: 20,
    fontWeight: "700",
    color: colors.textPrimary,
  },
  closeBtn: {
    width: 36,
    height: 36,
    borderRadius: 12,
    backgroundColor: colors.bgCard,
    alignItems: "center",
    justifyContent: "center",
  },
  subtitle: {
    marginTop: 8,
    fontSize: 13,
    lineHeight: 19,
    color: colors.textSecondary,
  },
  cameraWrap: {
    marginTop: 22,
    height: 290,
    borderRadius: 24,
    overflow: "hidden",
    backgroundColor: colors.bgCard,
    borderWidth: 1,
    borderColor: colors.border,
    alignItems: "center",
    justifyContent: "center",
  },
  frame: {
    width: 190,
    height: 190,
    borderRadius: 22,
    borderWidth: 2,
    borderColor: "rgba(56, 189, 248, 0.8)",
  },
  permBox: {
    alignItems: "center",
    padding: 24,
    gap: 12,
  },
  permText: {
    color: colors.textSecondary,
    fontSize: 13,
    textAlign: "center",
  },
  permBtn: {
    backgroundColor: colors.sky,
    borderRadius: 12,
    paddingHorizontal: 18,
    paddingVertical: 10,
  },
  permBtnText: {
    color: "#04111f",
    fontWeight: "700",
    fontSize: 13,
  },
  manualWrap: {
    marginTop: 24,
  },
  manualLabel: {
    fontSize: 12,
    fontWeight: "600",
    color: colors.textSecondary,
    marginBottom: 8,
  },
  inputRow: {
    flexDirection: "row",
    gap: 10,
  },
  input: {
    flex: 1,
    backgroundColor: colors.bgCard,
    borderRadius: 14,
    borderWidth: 1,
    borderColor: colors.border,
    paddingHorizontal: 14,
    paddingVertical: 12,
    color: colors.textPrimary,
    fontSize: 14,
  },
  connectBtn: {
    backgroundColor: colors.indigo,
    borderRadius: 14,
    paddingHorizontal: 18,
    justifyContent: "center",
  },
  connectText: {
    color: "#ffffff",
    fontWeight: "700",
    fontSize: 14,
  },
  status: {
    marginTop: 10,
    fontSize: 12,
    color: colors.sky,
  },
});
