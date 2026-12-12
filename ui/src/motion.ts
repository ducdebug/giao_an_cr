/**
 * Precision Motion Engine — Hỗ trợ FLIP Reordering, Cursor Spotlight & Exit Choreography
 * Tự động tôn trọng tùy chọn giảm chuyển động của hệ điều hành (prefers-reduced-motion).
 */

export function prefersReducedMotion(): boolean {
  return window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;
}

/** Ghi nhận tọa độ các phần tử có khóa định danh trước khi DOM thay đổi thứ tự. */
export function captureFlipRects(
  container: ParentNode | null,
  selector: string,
  keyAttr: string,
): Map<string, DOMRect> {
  const rects = new Map<string, DOMRect>();
  if (!container || prefersReducedMotion()) return rects;
  container.querySelectorAll<HTMLElement>(selector).forEach((el) => {
    const key = el.getAttribute(keyAttr);
    if (key) {
      rects.set(key, el.getBoundingClientRect());
    }
  });
  return rects;
}

/** Thực thi chuyển động trượt vật lý FLIP mượt mà sau khi danh sách cập nhật thứ tự. */
export function playFlipRects(
  container: ParentNode | null,
  selector: string,
  keyAttr: string,
  beforeRects: Map<string, DOMRect>,
  activeKey?: string | null,
): void {
  if (!container || beforeRects.size === 0 || prefersReducedMotion()) return;

  container.querySelectorAll<HTMLElement>(selector).forEach((el) => {
    const key = el.getAttribute(keyAttr);
    if (!key) return;
    const prev = beforeRects.get(key);
    if (!prev) return;
    const next = el.getBoundingClientRect();
    const dx = prev.left - next.left;
    const dy = prev.top - next.top;
    if (Math.abs(dx) < 1 && Math.abs(dy) < 1) return;

    const isPrimaryMoved = activeKey === key;
    if (isPrimaryMoved) {
      el.style.zIndex = '12';
    }

    const anim = el.animate(
      [
        {
          transform: `translate(${dx}px, ${dy}px)${isPrimaryMoved ? ' scale(1.015)' : ''}`,
        },
        {
          transform: 'translate(0, 0) scale(1)',
        },
      ],
      {
        duration: 340,
        easing: 'cubic-bezier(0.22, 1, 0.36, 1)',
      },
    );

    anim.onfinish = () => {
      if (isPrimaryMoved) {
        el.style.zIndex = '';
      }
    };
  });
}

/** Chạy hiệu ứng thu gọn / mờ dần trước khi xóa một phần tử khỏi giao diện. */
export function animateExit(
  el: HTMLElement | null,
  exitClass: string,
  durationMs = 200,
): Promise<void> {
  if (!el || prefersReducedMotion()) {
    return Promise.resolve();
  }
  el.classList.add(exitClass);
  return new Promise((resolve) => {
    window.setTimeout(resolve, durationMs);
  });
}

/** Gắn hiệu ứng vầng sáng tinh tế đi theo con trỏ chuột trên các thẻ bề mặt lớn. */
export function bindSpotlightSurfaces(root: ParentNode): void {
  if (prefersReducedMotion()) return;
  root.querySelectorAll<HTMLElement>('.spotlight-surface').forEach((card) => {
    if (card.dataset.spotlightBound === '1') return;
    card.dataset.spotlightBound = '1';
    let rafId: number | null = null;
    card.addEventListener('pointermove', (ev) => {
      if (rafId !== null) return;
      const clientX = ev.clientX;
      const clientY = ev.clientY;
      rafId = window.requestAnimationFrame(() => {
        const rect = card.getBoundingClientRect();
        card.style.setProperty('--spot-x', `${Math.round(clientX - rect.left)}px`);
        card.style.setProperty('--spot-y', `${Math.round(clientY - rect.top)}px`);
        rafId = null;
      });
    });
  });
}

/** Kích hoạt hiệu ứng nảy nhẹ (badge pop / button unlock) trên một phần tử. */
export function triggerMicroPop(el: HTMLElement | null, className = 'badge-pop'): void {
  if (!el || prefersReducedMotion()) return;
  el.classList.remove(className);
  // Buộc trình duyệt nhận diện lại chu kỳ animation một cách gọn nhẹ
  void el.offsetWidth;
  el.classList.add(className);
}
