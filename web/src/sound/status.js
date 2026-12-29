const labels = {
  paused: '已暂停', running: '本机记录中', locked: '等待解锁',
  off: '未启动采集', unavailable: '等待播放设备', starting: '正在连接'
};

export function recordingStatus(info) {
  return info.writeError ? '写入重试中' : labels[info.status] || '状态暂不可用';
}
