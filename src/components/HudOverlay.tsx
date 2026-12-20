import { Text, View } from "nsh";
import { snapshot } from "../store/omniaStore";

const BAR_WEIGHTS = [0.42, 0.72, 1.0, 0.85, 0.95, 0.65, 0.38];

export function HudOverlay() {
  const st = () => snapshot();
  const phase = () => st().phase;

  const dotColor = () => {
    switch (phase()) {
      case "recording":
        return "#ef4444";
      case "arming":
        return "#f59e0b";
      case "transcribing":
      case "converting":
        return "#3b82f6";
      case "done":
        return "#22c55e";
      case "error":
        return "#ef4444";
      default:
        return "#9ca3af";
    }
  };

  const elapsedSec = () => `${(st().elapsedMs / 1000).toFixed(1)}s`;

  return (
    <View
      style={{
        flex: 1,
        alignItems: "center",
        justifyContent: "center",
        paddingHorizontal: 8,
        paddingVertical: 6,
        backgroundColor: "transparent",
      }}
    >
      <View
        style={{
          minWidth: 240,
          maxWidth: 344,
          paddingHorizontal: 14,
          paddingVertical: 10,
          borderRadius: 16,
          backgroundColor: "rgba(18, 19, 24, 0.92)",
          borderWidth: 1,
          borderColor: "rgba(255, 255, 255, 0.14)",
          gap: 6,
        }}
      >
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: 10 }}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: 8, flex: 1 }}>
            <View
              style={{
                width: 9,
                height: 9,
                borderRadius: 99,
                backgroundColor: dotColor(),
              }}
            />
            <Text
              style={{
                color: "#f8fafc",
                fontSize: 12.5,
                fontWeight: "600",
                flexShrink: 1,
              }}
            >
              {st().hudTitle || "Omnia"}
            </Text>
          </View>

          <If when={phase() === "recording"}>
            <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: 2.5, height: 16 }}>
                {BAR_WEIGHTS.map((w, idx) => {
                  const level = Math.max(0.14, Math.min(1, st().audioLevel * w + (idx % 2 === 0 ? 0.1 : 0.05)));
                  const h = Math.round(4 + level * 12);
                  return (
                    <View
                      style={{
                        width: 2.5,
                        height: h,
                        borderRadius: 2,
                        backgroundColor: "#f87171",
                      }}
                    />
                  );
                })}
              </View>
              <Text style={{ color: "#cbd5e1", fontSize: 11, fontFamily: "monospace" }}>
                {elapsedSec()}
              </Text>
            </View>
          </If>
        </View>

        <If when={phase() === "arming"}>
          <View
            style={{
              height: 4,
              borderRadius: 99,
              backgroundColor: "rgba(255, 255, 255, 0.14)",
              overflow: "hidden",
            }}
          >
            <View
              style={{
                height: 4,
                width: `${Math.round(st().holdProgress * 100)}%`,
                borderRadius: 99,
                backgroundColor: "#f59e0b",
              }}
            />
          </View>
        </If>

        <If when={st().hudDetail.length > 0}>
          <Text
            class="truncate"
            style={{
              color: "#94a3b8",
              fontSize: 11,
            }}
          >
            {st().hudDetail}
          </Text>
        </If>
      </View>
    </View>
  );
}
