import { describe, expect, it } from "vitest";
import { demoSnapshot } from "./demo";
import { lyricsSourceHint, playbackAlert } from "./uiFeedback";
import type { AppPhase } from "./types";

describe("quiet listening interface", () => {
  it.each<AppPhase>(["ready", "analyzing", "candidate_required", "identifying", "resolving_lyrics"])(
    "does not display routine %s status", (phase) => {
      expect(playbackAlert({ ...demoSnapshot, phase, message: "请确认歌曲版本", notices: ["QQ 音乐：接口暂不可用"] })).toBeNull();
    }
  );

  it("names failed sources separately from ones that are merely not configured", () => {
    const hint = (notices: string[]) => lyricsSourceHint({ ...demoSnapshot, notices });
    expect(hint([])).toBeNull();
    expect(hint(["网易云：部分歌词请求超时，已保留可用结果"])).toBeNull();
    expect(hint(["QQ 音乐：HTTP 500，接口暂不可用"])).toBe("QQ 音乐暂时无法使用，可稍后重新匹配。");
    expect(hint(["LRCLIB：未配置歌词服务联系信息，已跳过此歌词源"])).toContain("可启用 LRCLIB");
  });

  it("keeps failures that need action", () => {
    expect(playbackAlert({ ...demoSnapshot, phase: "error", message: "导入失败" })).toBe("导入失败");
    expect(playbackAlert({ ...demoSnapshot, notices: ["媒体连接：读取失败"] })).toBe("播放器连接中断，正在重连。");
    expect(playbackAlert({ ...demoSnapshot, notices: ["Windows 凭据库读取失败"] })).toContain("无法读取密钥");
  });
});
