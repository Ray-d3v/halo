import React from "react";
import {
  AbsoluteFill,
  OffthreadVideo,
  interpolate,
  staticFile,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";

export const HaloDemo: React.FC = () => {
  const frame = useCurrentFrame();
  const { durationInFrames } = useVideoConfig();

  const progress = interpolate(frame, [0, durationInFrames - 1], [0, 100], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  return (
    <AbsoluteFill
      style={{
        background:
          "radial-gradient(circle at 68% 42%, rgba(59, 130, 246, 0.34), transparent 54%), radial-gradient(circle at 24% 78%, rgba(99, 102, 241, 0.24), transparent 50%), linear-gradient(145deg, #0d1628 0%, #152b52 52%, #1d427d 100%)",
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        padding: 28,
        boxSizing: "border-box",
      }}
    >
      {/* Pure real screen recording of Halo (no decorative text clutter) */}
      <div
        style={{
          width: 880,
          height: 506,
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          borderRadius: 24,
          overflow: "hidden",
        }}
      >
        <OffthreadVideo
          src={staticFile("halo-live.mp4")}
          style={{
            width: "100%",
            height: "100%",
            objectFit: "contain",
          }}
        />
      </div>

      {/* Minimal hairline progress bar at the very bottom */}
      <div
        style={{
          position: "absolute",
          left: 40,
          right: 40,
          bottom: 16,
          height: 2,
          borderRadius: 1,
          background: "rgba(255, 255, 255, 0.12)",
          overflow: "hidden",
        }}
      >
        <div
          style={{
            height: "100%",
            width: `${progress}%`,
            background: "rgba(255, 255, 255, 0.72)",
          }}
        />
      </div>
    </AbsoluteFill>
  );
};
