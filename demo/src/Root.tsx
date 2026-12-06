import React from "react";
import { Composition } from "remotion";
import { HaloDemo } from "./HaloDemo";

export const RemotionRoot: React.FC = () => {
  return (
    <Composition
      id="HaloDemo"
      component={HaloDemo}
      durationInFrames={202}
      fps={24}
      width={960}
      height={580}
    />
  );
};
