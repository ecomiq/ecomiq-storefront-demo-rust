for (const stepper of document.querySelectorAll("[data-stepper]")) {
  const input = stepper.querySelector("input");
  const [less, more] = stepper.querySelectorAll("button[data-step]");
  const min = Number(input.min || 1);
  const max = Number(input.max || 99);

  function sync() {
    const value = Number(input.value);
    less.disabled = value <= min;
    more.disabled = value >= max;
  }

  function step(delta) {
    const value = Number(input.value) || min;
    input.value = String(Math.min(Math.max(value + delta, min), max));
    sync();
  }

  less.addEventListener("click", () => step(-1));
  more.addEventListener("click", () => step(1));
  input.addEventListener("input", sync);
  less.hidden = false;
  more.hidden = false;
  stepper.dataset.ready = "";
  sync();
}

const geo = document.querySelector("form[data-geo]");

if (geo !== null) {
  const department = geo.elements.namedItem("departmentCode");
  const province = geo.elements.namedItem("provinceCode");
  const district = geo.elements.namedItem("districtCode");

  function fill(select, areas) {
    select.replaceChildren(new Option("Elige…", ""));
    for (const area of areas) {
      select.add(new Option(area.name, area.code));
    }
  }

  function showDistricts(areas) {
    fill(district, areas);
    district.closest(".float").hidden = areas.length === 0;
    district.required = areas.length > 0;
  }

  async function load(path, name, code) {
    if (code === "") return [];
    const response = await fetch(`${path}?${name}=${encodeURIComponent(code)}`);
    if (!response.ok) return [];
    return response.json();
  }

  if (department !== null && province !== null && district !== null) {
    department.addEventListener("change", async () => {
      fill(province, await load("/geo/provinces", "departmentCode", department.value));
      showDistricts([]);
    });

    province.addEventListener("change", async () => {
      showDistricts(await load("/geo/districts", "provinceCode", province.value));
    });
  }
}
