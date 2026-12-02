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

  const chart = {
    meningioma: ["TRAINING-HWANG", "2026-01-01", "HWANG-T1"],
    schwannoma: ["TRAINING-VS101", "1996-12-26", "1.3.6.1.4.1.14519.5.2.1.131024375573867254982678546684637843673"],
  };
  const held = () => element("workspace").hidden && element("model").hidden;
  function match(values) {
    ["chart-case-id", "chart-date", "chart-series"].forEach((id, index) => {
      element(id).value = values[index];
    });
    element("match-appointment").click();
  }
  async function approve() {
    element("start-contour-review").click();
    element("reviewer").value = "Practice reviewer";
    const side = element("reviewed-side");
    side.value = "Right";
    side.dispatchEvent(new Event("change", { bubbles: true }));
    if (!element("approve-contour").disabled) throw new Error("Approval was offered before all three planes were visible.");
    for (const plane of ["axial", "coronal", "sagittal"]) {
      element(plane).click();
      element("finding-to-scan").click();
    }
    if (element("approve-contour").disabled) throw new Error("The reviewed planes did not enable approval.");
    element("approve-contour").click();
    await waitFor(() => text("contour-status") === "Right · Approved by Practice reviewer", "contour approval");
    element("axial").click();
  }

  try {
    const picker = element("case-list");
    await waitFor(() => !picker.disabled && !element("appointment-panel").hidden, "the meningioma appointment hold");
    const initialCase = text("case-title");
    if (!held()) throw new Error("The initial presentation was visible before chart match.");
    match(chart.meningioma);
    await waitFor(() => text("contour-status") === "Contour review required", "the matched meningioma MRI");
    await approve();
    picker.value = "schwannoma";
    picker.dispatchEvent(new Event("change", { bubbles: true }));
    const sourceHeldDuringSwitch = element("case-summary").hidden && element("workspace").hidden;
    await waitFor(
      () => text("case-title") === "Vestibular schwannoma consultation"
        && !element("open-clinician").disabled,
      "the vestibular schwannoma case",
    );
    for (const wrong of [chart.meningioma, [chart.schwannoma[0], chart.schwannoma[1], "1.2.3"]]) {
      match(wrong);
      if (!held() || !text("appointment-hold").includes("mismatch")) {
        throw new Error("A wrong appointment or series did not hold the presentation.");
      }
    }
    match(chart.schwannoma);
    await waitFor(() => text("contour-status") === "Contour review required", "the matched schwannoma MRI");
    await approve();
    element("recheck-contour").click();
    element("reviewer").value = "Practice reviewer";
    element("reject-contour").click();
    await waitFor(() => text("contour-status") === "Contour rejected by Practice reviewer", "contour rejection");
    if (element("workspace").hidden || !element("model").hidden || !element("finding-outline-control").hidden
      || !element("open-print").disabled) {
      throw new Error("Rejection did not hold 3D and keep only the source MRI.");
    }
    element("recheck-appointment").click();
    if (!held()) throw new Error("Rechecking the appointment left the presentation open.");
    match(chart.schwannoma);
    await waitFor(() => text("contour-status") === "Contour rejected by Practice reviewer", "saved rejection");
    await approve();
    const canvas = element("mri");
    const sourceVisible = canvas.getBoundingClientRect().width > 0
      && canvas.closest("section").getAttribute("aria-labelledby") === "scan-heading";
    const before = text("data-point");
    const slice = element("clinical-slice");
    const selectSlice27 = () => {
      slice.value = "27";
      slice.dispatchEvent(new Event("input", { bubbles: true }));
    };
    selectSlice27();
    const after = text("data-point");
    const pixels = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height).data;
    let hasScan = false;
    for (let i = 0; i < pixels.length; i += 4) {
      if (pixels[i] > 90 && pixels[i] === pixels[i + 1] && pixels[i] === pixels[i + 2]) {
        hasScan = true;
        break;
      }
    }
    element("finding-to-scan").click();
    const returned = text("data-point");
    const sourceFocused = document.activeElement === element("scan-heading");
    const planeReturns = {};
    for (const plane of ["coronal", "sagittal"]) {
      element(plane).click();
      const sourcePoint = text("data-point");
      element("next-slice").click();
      if (text("data-point") === sourcePoint) throw new Error(`The ${plane} slice did not change.`);
      element("finding-to-scan").click();
      if (text("data-point") !== sourcePoint || document.activeElement !== element("scan-heading")) {
        throw new Error(`Finding → Scan did not restore the ${plane} source and focus.`);
      }
      planeReturns[plane] = sourcePoint;
    }
    element("axial").click();
    selectSlice27();
    element("open-clinician").click();
    const details = element("clinician-dialog");
    if (!details.open) throw new Error("Clinician details did not open.");
    const result = {
      initialCase,
      workbenchTitle: document.title,
      case: text("data-case"),
      source: element("data-source").href,
      sourceVisible,
      sourceHeldDuringSwitch,
      sourceFocused,
      reviewWorkflow: true,
      before,
      after,
      returned,
      planeReturns,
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
