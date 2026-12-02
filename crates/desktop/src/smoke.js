// Run only in an installed application's release smoke test.
document.addEventListener("DOMContentLoaded", async () => {
  const element = (id) => document.getElementById(id);
  const text = (id) => element(id).textContent.trim();
  const post = (value) => window.ipc.postMessage(JSON.stringify(value));
  const deadline = performance.now() + 75000;
  async function waitFor(check, description) {
    while (!check()) {
      if (performance.now() >= deadline) {
        throw new Error(`Timed out waiting for ${description}. ${text("case-status")}`);
      }
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
  }

  try {
    const picker = element("case-list");
    await waitFor(() => !picker.disabled && !element("workspace").hidden, "the meningioma case");
    const initialCase = text("case-title");
    picker.value = "schwannoma";
    picker.dispatchEvent(new Event("change", { bubbles: true }));
    await waitFor(
      () => text("case-title") === "Vestibular schwannoma consultation"
        && !element("open-clinician").disabled,
      "the vestibular schwannoma case",
    );
    element("open-clinician").click();
    const details = element("clinician-dialog");
    if (!details.open) throw new Error("Source MRI details did not open.");
    const before = text("data-point");
    const slice = element("clinical-slice");
    slice.value = "27";
    slice.dispatchEvent(new Event("input", { bubbles: true }));
    const canvas = element("mri");
    const pixels = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height).data;
    let hasScan = false;
    for (let i = 0; i < pixels.length; i += 4) {
      if (pixels[i] > 90 && pixels[i] === pixels[i + 1] && pixels[i] === pixels[i + 2]) {
        hasScan = true;
        break;
      }
    }
    const result = {
      initialCase,
      case: text("data-case"),
      source: element("data-source").href,
      before,
      after: text("data-point"),
      hasScan,
      webgl2: element("no-webgl").hidden,
    };
    details.close();
    element("open-print").click();
    if (!element("print-dialog").open || element("download-stl").disabled) {
      throw new Error("The STL export dialog did not open.");
    }
    result.printSlice = text("print-slice");
    post(result);
    element("download-stl").click();
  } catch (error) {
    post({ error: error.message });
  }
}, { once: true });
