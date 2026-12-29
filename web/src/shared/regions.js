/* Keep a dashboard failure and its status message local to its own region. */
export function region(label, ...containerIds) {
  const notices = new Map();

  function failed(error) {
    console.error(`迹录 · ${label}`, error);
    for (const id of containerIds) {
      const host = document.getElementById(id);
      if (!host || notices.get(id)?.isConnected) continue;
      const notice = document.createElement('p');
      notice.className = 'notice warning';
      notice.setAttribute('role', 'status');
      notice.textContent = `${label}暂时无法显示，可刷新页面重试。`;
      host.prepend(notice);
      notices.set(id, notice);
    }
  }

  function recovered(value) {
    for (const notice of notices.values()) notice.remove();
    notices.clear();
    return value;
  }

  return function run(work) {
    try {
      const value = work();
      return value instanceof Promise ? value.then(recovered, failed) : recovered(value);
    } catch (error) {
      failed(error);
    }
  };
}
