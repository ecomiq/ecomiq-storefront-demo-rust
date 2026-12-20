use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use askama::Template;
use axum::Json;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::Deserialize;
use tokio::sync::RwLock;

use crate::ecomiq::{
    Address, AddressInput, ApiError, Area, BankAccount, BankAccountType, BuyerInput, Cart,
    CartTotals, Checkout, Order, OrderStatus, OrderStep, PaymentStatus, PromotionTarget,
    ShippingMethodInput, ShippingOptions, ShippingRate, Store, Storefront, Variant,
};
use crate::money::Money;
use crate::views::{
    AreaChoice, AreaLabels, CartLine, CartPage, CatalogPage, DetailsForm, DetailsPage,
    Instructions, Layout, MessagePage, MethodChoice, OrderLine, OrderPage, PageLink, PaymentPage,
    ProductCard, ProductPage, ProgressStep, PromotionLine, RateChoice, ShipTo, ShippingGroupChoice,
    ShippingPage, Summary, SummaryLine, VariantChoice, current_year,
};

const CART_COOKIE: &str = "ecomiq_cart";
const PAGE_SIZE: u32 = 24;
const STORE_TTL: Duration = Duration::from_secs(300);

#[derive(Clone)]
pub struct AppState {
    api: Storefront,
    store: Arc<RwLock<Option<(Instant, Store)>>>,
}

impl AppState {
    pub fn new(api: Storefront) -> Self {
        Self {
            api,
            store: Arc::new(RwLock::new(None)),
        }
    }

    async fn store(&self) -> Result<Store, ApiError> {
        if let Some((loaded_at, store)) = self.store.read().await.as_ref()
            && loaded_at.elapsed() < STORE_TTL
        {
            return Ok(store.clone());
        }
        let store = self.api.settings().await?.store;
        *self.store.write().await = Some((Instant::now(), store.clone()));
        Ok(store)
    }

    async fn context(&self, jar: &CookieJar) -> Result<Context, AppError> {
        let store = self.store().await?;
        let mut cart = None;
        if let Some(token) = cart_token(jar) {
            match self.api.cart(&token).await {
                Ok(found) if found.is_open() => cart = Some(found),
                Ok(_) => {}
                Err(error) if error.is_cart_gone() => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(Context { store, cart })
    }
}

struct Context {
    store: Store,
    cart: Option<Cart>,
}

impl Context {
    fn layout(&self, title: &str) -> Layout {
        let mut cart_count = 0;
        if let Some(cart) = &self.cart {
            cart_count = cart.items.iter().map(|item| item.quantity).sum();
        }
        Layout {
            store_name: self.store.name.clone(),
            title: title.to_string(),
            cart_count,
            year: current_year(),
        }
    }

    fn money(&self, currency: &str) -> Money {
        Money::new(currency, &self.store.country_code)
    }

    fn open_cart(&self) -> Option<&Cart> {
        self.cart.as_ref().filter(|cart| !cart.items.is_empty())
    }
}

pub enum AppError {
    Api(ApiError),
    Template(askama::Error),
}

impl From<ApiError> for AppError {
    fn from(error: ApiError) -> Self {
        AppError::Api(error)
    }
}

impl From<askama::Error> for AppError {
    fn from(error: askama::Error) -> Self {
        AppError::Template(error)
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = match &self {
            AppError::Api(error) => {
                tracing::error!(%error, "Storefront API");
                StatusCode::BAD_GATEWAY
            }
            AppError::Template(error) => {
                tracing::error!(%error, "Plantilla");
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        let page = MessagePage {
            layout: Layout::fallback(),
            heading: "Algo salió mal".to_string(),
            message: "No pudimos cargar la tienda. Inténtalo de nuevo en unos segundos."
                .to_string(),
        };
        let body = page
            .render()
            .unwrap_or_else(|_| "No pudimos cargar la tienda.".to_string());
        (status, Html(body)).into_response()
    }
}

fn render(page: impl Template) -> Result<Response, AppError> {
    render_status(StatusCode::OK, page)
}

fn render_status(status: StatusCode, page: impl Template) -> Result<Response, AppError> {
    Ok((status, Html(page.render()?)).into_response())
}

fn status_for(error: &Option<String>) -> StatusCode {
    if error.is_some() {
        return StatusCode::UNPROCESSABLE_ENTITY;
    }
    StatusCode::OK
}

#[derive(Deserialize)]
pub struct CatalogQuery {
    page: Option<u32>,
    q: Option<String>,
}

pub async fn catalog(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(query): Query<CatalogQuery>,
) -> Result<Response, AppError> {
    let context = state.context(&jar).await?;
    let search = query.q.unwrap_or_default().trim().to_string();
    let page = query.page.unwrap_or(1).max(1);
    let result = state.api.products(page, PAGE_SIZE, &search).await?;
    let money = context.money(&context.store.currency);
    let products = result
        .products
        .iter()
        .enumerate()
        .map(|(index, product)| ProductCard {
            url: format!("/products/{}", product.slug),
            name: product.name.clone(),
            brand: product.brand.clone().filter(|brand| !brand.is_empty()),
            image: product.image_url.clone(),
            price: money.format(product.price),
            compare_at: compare_at(&money, product.price, product.compare_at_price),
            sold_out: !product.is_available,
            eager: index < 4,
        })
        .collect();
    let mut heading = "Productos".to_string();
    if !search.is_empty() {
        heading = format!("Resultados para «{search}»");
    }
    let mut previous_url = None;
    let mut next_url = None;
    let mut pages = Vec::new();
    if result.total_pages > 1 {
        let current = page.min(result.total_pages);
        if current > 1 {
            previous_url = Some(catalog_url(current - 1, &search));
        }
        if current < result.total_pages {
            next_url = Some(catalog_url(current + 1, &search));
        }
        pages = page_links(current, result.total_pages, &search);
    }
    render(CatalogPage {
        layout: context.layout(&heading),
        heading,
        query: search,
        count: result.total_count,
        products,
        previous_url,
        next_url,
        pages,
    })
}

fn page_links(current: u32, total: u32, search: &str) -> Vec<PageLink> {
    let mut numbers: Vec<u32> = (1..=total).collect();
    if total > 7 {
        numbers = vec![
            1,
            current.saturating_sub(1).max(1),
            current,
            (current + 1).min(total),
            total,
        ];
        numbers.sort_unstable();
        numbers.dedup();
    }
    let mut links = Vec::new();
    let mut previous = 0;
    for number in numbers {
        if previous != 0 && number > previous + 1 {
            links.push(PageLink {
                label: "…".to_string(),
                url: None,
                current: false,
            });
        }
        links.push(PageLink {
            label: number.to_string(),
            url: Some(catalog_url(number, search)),
            current: number == current,
        });
        previous = number;
    }
    links
}

fn catalog_url(page: u32, search: &str) -> String {
    let mut params = Vec::new();
    if !search.is_empty() {
        params.push(("q", search.to_string()));
    }
    if page > 1 {
        params.push(("page", page.to_string()));
    }
    if params.is_empty() {
        return "/".to_string();
    }
    format!(
        "/?{}",
        serde_urlencoded::to_string(params).unwrap_or_default()
    )
}

pub async fn product(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(slug): Path<String>,
) -> Result<Response, AppError> {
    let context = state.context(&jar).await?;
    show_product(&state, &context, &slug, None).await
}

async fn show_product(
    state: &AppState,
    context: &Context,
    slug: &str,
    error: Option<String>,
) -> Result<Response, AppError> {
    let product = match state.api.product(slug).await {
        Ok(product) => product,
        Err(error) if error.status() == Some(404) => return not_found(context),
        Err(error) => return Err(error.into()),
    };
    let money = context.money(&context.store.currency);
    let mut images: Vec<String> = product
        .images
        .iter()
        .map(|image| image.url.clone())
        .collect();
    if images.is_empty()
        && let Some(url) = &product.image_url
    {
        images.push(url.clone());
    }
    let first_available = product
        .variants
        .iter()
        .position(|variant| variant.is_available);
    let variants = product
        .variants
        .iter()
        .enumerate()
        .map(|(index, variant)| VariantChoice {
            id: variant.id.clone(),
            label: variant_label(variant),
            available: variant.is_available,
            selected: Some(index) == first_available,
        })
        .collect();
    let description = product
        .description
        .as_deref()
        .map(ammonia::clean)
        .unwrap_or_default();
    render_status(
        status_for(&error),
        ProductPage {
            layout: context.layout(&product.name),
            name: product.name.clone(),
            slug: product.slug.clone(),
            brand: product.brand.clone().filter(|brand| !brand.is_empty()),
            images,
            price: money.format(product.price),
            compare_at: compare_at(&money, product.price, product.compare_at_price),
            variants,
            can_buy: first_available.is_some(),
            description,
            error,
        },
    )
}

fn variant_label(variant: &Variant) -> String {
    let values: Vec<&str> = variant
        .options
        .iter()
        .filter_map(|option| option.value.as_deref())
        .collect();
    if !values.is_empty() {
        return values.join(" / ");
    }
    variant.sku.clone().unwrap_or_else(|| "Única".to_string())
}

fn compare_at(money: &Money, price: f64, compare_at_price: Option<f64>) -> Option<String> {
    compare_at_price
        .filter(|value| *value > price)
        .map(|value| money.format(value))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddItemForm {
    slug: String,
    variant_id: String,
    quantity: u32,
    #[serde(default)]
    buy: Option<String>,
}

pub async fn add_item(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Form(form): Form<AddItemForm>,
) -> Result<Response, AppError> {
    let mut token = match cart_token(&jar) {
        Some(token) => token,
        None => state.api.create_cart().await?.token,
    };
    let mut result = state
        .api
        .add_item(&token, &form.variant_id, form.quantity)
        .await;
    if matches!(&result, Err(error) if error.is_cart_gone()) {
        token = state.api.create_cart().await?.token;
        result = state
            .api
            .add_item(&token, &form.variant_id, form.quantity)
            .await;
    }
    let jar = jar.add(cart_cookie(token, is_https(&headers)));
    let mut next = "/cart";
    if form.buy.is_some() {
        next = "/checkout";
    }
    match result {
        Ok(_) => Ok((jar, Redirect::to(next)).into_response()),
        Err(error) if error.is_rejection() => {
            let context = state.context(&jar).await?;
            let page =
                show_product(&state, &context, &form.slug, Some(buyer_message(&error))).await?;
            Ok((jar, page).into_response())
        }
        Err(error) => Err(error.into()),
    }
}

pub async fn cart(State(state): State<AppState>, jar: CookieJar) -> Result<Response, AppError> {
    let context = state.context(&jar).await?;
    show_cart(&context, None)
}

fn show_cart(context: &Context, error: Option<String>) -> Result<Response, AppError> {
    let mut page = CartPage {
        layout: context.layout("Carrito"),
        count: 0,
        lines: Vec::new(),
        subtotal: String::new(),
        discount: None,
        shipping: None,
        shipping_promotions: Vec::new(),
        tax: None,
        total: String::new(),
        error,
    };
    if let Some(cart) = context.open_cart() {
        let money = context.money(&cart.currency_code);
        page.count = cart.items.iter().map(|item| item.quantity).sum();
        page.lines = cart
            .items
            .iter()
            .map(|item| CartLine {
                id: item.id.clone(),
                url: product_url(item.product_handle.as_deref()),
                title: item.title.clone(),
                variant: variant_of(&item.title, item.variant_label.as_deref()),
                image: item.thumbnail.clone(),
                unit_price: money.format(item.unit_price),
                quantity: item.quantity,
                less: item.quantity.saturating_sub(1),
                more: item.quantity + 1,
                total: money.format(item.unit_price * f64::from(item.quantity)),
            })
            .collect();
        page.subtotal = money.format(cart.totals.subtotal);
        page.discount = discount(&money, items_discount(&cart.totals));
        if !cart.shipping_methods.is_empty() {
            page.shipping = Some(price_or_free(&money, cart.totals.shipping_total));
        }
        page.shipping_promotions = shipping_promotions(&money, cart);
        page.tax = tax(&money, cart.totals.tax_total);
        page.total = money.format(cart.totals.total);
    }
    let status = status_for(&page.error);
    render_status(status, page)
}

fn product_url(handle: Option<&str>) -> String {
    match handle {
        Some(handle) => format!("/products/{handle}"),
        None => "/".to_string(),
    }
}

#[derive(Deserialize)]
pub struct QuantityForm {
    quantity: u32,
}

pub async fn update_item(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(item_id): Path<String>,
    Form(form): Form<QuantityForm>,
) -> Result<Response, AppError> {
    let Some(token) = cart_token(&jar) else {
        return Ok(Redirect::to("/cart").into_response());
    };
    match state.api.update_item(&token, &item_id, form.quantity).await {
        Ok(_) => Ok(Redirect::to("/cart").into_response()),
        Err(error) if error.is_rejection() => {
            let context = state.context(&jar).await?;
            show_cart(&context, Some(buyer_message(&error)))
        }
        Err(error) => Err(error.into()),
    }
}

pub async fn remove_item(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(item_id): Path<String>,
) -> Result<Response, AppError> {
    let Some(token) = cart_token(&jar) else {
        return Ok(Redirect::to("/cart").into_response());
    };
    match state.api.remove_item(&token, &item_id).await {
        Ok(()) => Ok(Redirect::to("/cart").into_response()),
        Err(error) if error.is_rejection() => {
            let context = state.context(&jar).await?;
            show_cart(&context, Some(buyer_message(&error)))
        }
        Err(error) => Err(error.into()),
    }
}

pub async fn details(State(state): State<AppState>, jar: CookieJar) -> Result<Response, AppError> {
    let context = state.context(&jar).await?;
    let Some(cart) = context.open_cart() else {
        return Ok(Redirect::to("/cart").into_response());
    };
    let address = cart.shipping_address.clone().unwrap_or_default();
    let form = DetailsForm {
        email: cart.email.clone().unwrap_or_default(),
        phone: cart.phone.clone().unwrap_or_default(),
        first_name: cart.first_name.clone().unwrap_or_default(),
        last_name: cart.last_name.clone().unwrap_or_default(),
        address1: address.address1.unwrap_or_default(),
        address2: address.address2.unwrap_or_default(),
        department_code: address.department_code.unwrap_or_default(),
        province_code: address.province_code.unwrap_or_default(),
        district_code: address.district_code.unwrap_or_default(),
    };
    show_details(&state, &context, cart, form, None).await
}

struct AddressAreas {
    departments: Vec<Area>,
    provinces: Vec<Area>,
    districts: Vec<Area>,
}

async fn address_areas(
    api: &Storefront,
    country: &str,
    department_code: &str,
    province_code: &str,
) -> Result<AddressAreas, ApiError> {
    let departments = api.departments(country).await?;
    let mut provinces = Vec::new();
    if departments.iter().any(|area| area.code == department_code) {
        provinces = api.provinces(country, department_code).await?;
    }
    let mut districts = Vec::new();
    if provinces.iter().any(|area| area.code == province_code) {
        districts = api.districts(country, province_code).await?;
    }
    Ok(AddressAreas {
        departments,
        provinces,
        districts,
    })
}

async fn show_details(
    state: &AppState,
    context: &Context,
    cart: &Cart,
    form: DetailsForm,
    error: Option<String>,
) -> Result<Response, AppError> {
    let country = &context.store.country_code;
    let areas = address_areas(
        &state.api,
        country,
        &form.department_code,
        &form.province_code,
    )
    .await?;
    render_status(
        status_for(&error),
        DetailsPage {
            layout: context.layout("Datos de envío"),
            summary: summary(&context.money(&cart.currency_code), cart),
            labels: area_labels(country),
            departments: area_choices(&areas.departments, &form.department_code),
            provinces: area_choices(&areas.provinces, &form.province_code),
            districts: area_choices(&areas.districts, &form.district_code),
            form,
            error,
        },
    )
}

fn area_choices(areas: &[Area], selected: &str) -> Vec<AreaChoice> {
    areas
        .iter()
        .map(|area| AreaChoice {
            code: area.code.clone(),
            name: area.name.clone(),
            selected: area.code == selected,
        })
        .collect()
}

fn area_labels(country: &str) -> AreaLabels {
    match country {
        "PE" => AreaLabels {
            level1: "Departamento",
            level2: "Provincia",
            level3: "Distrito",
        },
        "CO" => AreaLabels {
            level1: "Departamento",
            level2: "Municipio",
            level3: "Localidad",
        },
        _ => AreaLabels {
            level1: "Región",
            level2: "Ciudad",
            level3: "Distrito",
        },
    }
}

pub async fn save_details(
    State(state): State<AppState>,
    jar: CookieJar,
    Form(form): Form<DetailsForm>,
) -> Result<Response, AppError> {
    let context = state.context(&jar).await?;
    let Some(cart) = context.open_cart() else {
        return Ok(Redirect::to("/cart").into_response());
    };
    let form = form.trimmed();
    let country = context.store.country_code.clone();
    let areas = address_areas(
        &state.api,
        &country,
        &form.department_code,
        &form.province_code,
    )
    .await?;
    let department = areas
        .departments
        .iter()
        .find(|area| area.code == form.department_code);
    let province = areas
        .provinces
        .iter()
        .find(|area| area.code == form.province_code);
    let district = areas
        .districts
        .iter()
        .find(|area| area.code == form.district_code);
    let (Some(department), Some(province)) = (department, province) else {
        let message = "Elige la ubicación completa de la dirección.".to_string();
        return show_details(&state, &context, cart, form, Some(message)).await;
    };
    if !areas.districts.is_empty() && district.is_none() {
        let message = "Elige la ubicación completa de la dirección.".to_string();
        return show_details(&state, &context, cart, form, Some(message)).await;
    }
    let buyer = BuyerInput {
        email: &form.email,
        phone: &form.phone,
        first_name: &form.first_name,
        last_name: &form.last_name,
    };
    let address = AddressInput {
        name: format!("{} {}", form.first_name, form.last_name),
        phone: form.phone.clone(),
        address1: form.address1.clone(),
        address2: Some(form.address2.clone()).filter(|value| !value.is_empty()),
        department: department.name.clone(),
        department_code: department.code.clone(),
        province: province.name.clone(),
        province_code: province.code.clone(),
        district: district.map(|area| area.name.clone()),
        district_code: district.map(|area| area.code.clone()),
        city: province.name.clone(),
        country_code: country,
    };
    let saved = match state.api.update_buyer(&cart.token, &buyer).await {
        Ok(_) => {
            state
                .api
                .update_shipping_address(&cart.token, &address)
                .await
        }
        Err(error) => Err(error),
    };
    match saved {
        Ok(_) => Ok(Redirect::to("/checkout/shipping").into_response()),
        Err(error) if error.is_rejection() => {
            let message = buyer_message(&error);
            show_details(&state, &context, cart, form, Some(message)).await
        }
        Err(error) => Err(error.into()),
    }
}

pub async fn shipping(State(state): State<AppState>, jar: CookieJar) -> Result<Response, AppError> {
    let context = state.context(&jar).await?;
    let Some(cart) = context.open_cart() else {
        return Ok(Redirect::to("/cart").into_response());
    };
    if cart.shipping_address.is_none() {
        return Ok(Redirect::to("/checkout").into_response());
    }
    let options = state.api.shipping_options(&cart.token).await?;
    if options.groups.is_empty() {
        return Ok(Redirect::to("/checkout/payment").into_response());
    }
    show_shipping(&context, cart, &options, None)
}

fn show_shipping(
    context: &Context,
    cart: &Cart,
    options: &ShippingOptions,
    error: Option<String>,
) -> Result<Response, AppError> {
    let money = context.money(&cart.currency_code);
    let count = options.groups.len();
    let groups = options
        .groups
        .iter()
        .enumerate()
        .map(|(index, group)| {
            let chosen = cart
                .shipping_methods
                .iter()
                .find(|method| {
                    method.seller_id == group.seller_id
                        && method.shipping_profile_id == group.shipping_profile_id
                })
                .map(|method| method.key());
            let rates = group
                .rates
                .iter()
                .enumerate()
                .map(|(position, rate)| {
                    let key = rate.key();
                    let checked = match &chosen {
                        Some(chosen) => *chosen == key,
                        None => position == 0,
                    };
                    let (price, original) = rate_prices(&money, rate.price, rate.discounted_price);
                    RateChoice {
                        name: rate
                            .display_name
                            .clone()
                            .unwrap_or_else(|| rate.name.clone()),
                        detail: rate_detail(rate),
                        price,
                        original,
                        checked,
                        key,
                    }
                })
                .collect();
            ShippingGroupChoice {
                legend: group_legend(index, count, group.seller_name.as_deref()),
                field: format!("rate_{index}"),
                rates,
            }
        })
        .collect();
    render_status(
        status_for(&error),
        ShippingPage {
            layout: context.layout("Envío"),
            summary: summary(&money, cart),
            contact: contact_line(cart),
            address: cart_address(cart),
            groups,
            error,
        },
    )
}

fn contact_line(cart: &Cart) -> String {
    [cart.email.as_deref(), cart.phone.as_deref()]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn cart_address(cart: &Cart) -> String {
    cart.shipping_address
        .as_ref()
        .map(address_line)
        .unwrap_or_default()
}

fn address_line(address: &Address) -> String {
    [
        address.address1.as_deref(),
        address.district.as_deref(),
        address.province.as_deref(),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(", ")
}

fn group_legend(index: usize, count: usize, seller: Option<&str>) -> String {
    if count == 1 {
        return "Envío".to_string();
    }
    let mut legend = format!("Envío {} de {count}", index + 1);
    if let Some(seller) = seller.filter(|seller| !seller.is_empty()) {
        legend.push_str(&format!(" · {seller}"));
    }
    legend
}

fn rate_detail(rate: &ShippingRate) -> Option<String> {
    if let Some(description) = rate.description.as_ref().filter(|text| !text.is_empty()) {
        return Some(description.clone());
    }
    match rate.estimated_delivery_days {
        Some(1) => Some("Entrega en 1 día".to_string()),
        Some(days) => Some(format!("Entrega en {days} días")),
        None => None,
    }
}

pub async fn save_shipping(
    State(state): State<AppState>,
    jar: CookieJar,
    Form(fields): Form<Vec<(String, String)>>,
) -> Result<Response, AppError> {
    let context = state.context(&jar).await?;
    let Some(cart) = context.open_cart() else {
        return Ok(Redirect::to("/cart").into_response());
    };
    let options = state.api.shipping_options(&cart.token).await?;
    let chosen: HashMap<String, String> = fields.into_iter().collect();
    let mut selections = Vec::new();
    for (index, group) in options.groups.iter().enumerate() {
        let key = chosen.get(&format!("rate_{index}"));
        let Some(rate) = group.rates.iter().find(|rate| Some(&rate.key()) == key) else {
            let message = "Elige un envío.".to_string();
            return show_shipping(&context, cart, &options, Some(message));
        };
        selections.push(ShippingMethodInput::new(group, rate));
    }
    for selection in &selections {
        if let Err(error) = state.api.set_shipping_method(&cart.token, selection).await {
            if error.is_rejection() {
                return show_shipping(&context, cart, &options, Some(buyer_message(&error)));
            }
            return Err(error.into());
        }
    }
    Ok(Redirect::to("/checkout/payment").into_response())
}

pub async fn payment(State(state): State<AppState>, jar: CookieJar) -> Result<Response, AppError> {
    let context = state.context(&jar).await?;
    let Some(cart) = context.open_cart() else {
        return Ok(Redirect::to("/cart").into_response());
    };
    if cart.shipping_address.is_none() {
        return Ok(Redirect::to("/checkout").into_response());
    }
    if cart.needs_shipping() && cart.shipping_methods.is_empty() {
        return Ok(Redirect::to("/checkout/shipping").into_response());
    }
    let checkout = state.api.checkout(&cart.token).await?;
    show_payment(&context, &checkout, None)
}

fn show_payment(
    context: &Context,
    checkout: &Checkout,
    error: Option<String>,
) -> Result<Response, AppError> {
    let money = context.money(&checkout.cart.currency_code);
    let methods = checkout
        .payment_methods
        .methods
        .iter()
        .filter(|method| method.is_supported())
        .map(|method| MethodChoice {
            code: method.code.clone(),
            name: method.name.clone(),
            description: method.description.clone().filter(|text| !text.is_empty()),
        })
        .collect();
    let cart = &checkout.cart;
    render_status(
        status_for(&error),
        PaymentPage {
            layout: context.layout("Pago"),
            summary: summary(&money, cart),
            contact: contact_line(cart),
            address: cart_address(cart),
            shipping: shipping_line(&money, cart),
            methods,
            error,
        },
    )
}

fn shipping_line(money: &Money, cart: &Cart) -> Option<String> {
    if cart.shipping_methods.is_empty() {
        return None;
    }
    let price = price_or_free(money, cart.totals.shipping_total);
    let names: Vec<&str> = cart
        .shipping_methods
        .iter()
        .filter_map(|method| method.name.as_deref())
        .filter(|name| !name.is_empty())
        .collect();
    if names.is_empty() {
        return Some(price);
    }
    Some(format!("{} · {price}", names.join(", ")))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentForm {
    payment_method_code: String,
}

pub async fn place_order(
    State(state): State<AppState>,
    jar: CookieJar,
    Form(form): Form<PaymentForm>,
) -> Result<Response, AppError> {
    let context = state.context(&jar).await?;
    let Some(cart) = context.open_cart() else {
        return Ok(Redirect::to("/cart").into_response());
    };
    match state
        .api
        .place_order(&cart.token, &form.payment_method_code)
        .await
    {
        Ok(order) => {
            let jar = jar.remove(Cookie::build(CART_COOKIE).path("/"));
            let target = match order.redirect_url() {
                Some(url) => url.to_string(),
                None => format!("/orders/{}", order.status_token),
            };
            tracing::info!(order = %order.order_number, "Pedido creado");
            Ok((jar, Redirect::to(&target)).into_response())
        }
        Err(error) if error.is_rejection() => {
            let checkout = state.api.checkout(&cart.token).await?;
            show_payment(&context, &checkout, Some(buyer_message(&error)))
        }
        Err(error) => Err(error.into()),
    }
}

pub async fn order(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(token): Path<String>,
) -> Result<Response, AppError> {
    let context = state.context(&jar).await?;
    if !is_token(&token) {
        return order_not_found(&context);
    }
    let status = match state.api.order_status(&token).await {
        Ok(status) => status,
        Err(error) if error.status() == Some(404) => return order_not_found(&context),
        Err(error) => return Err(error.into()),
    };
    let time_zone = &context.store.time_zone;
    let money = context.money(&status.order.currency_code);
    let instructions = payment_instructions(&status, time_zone);
    let order = &status.order;
    let mut due = None;
    if status.balance_due > 0.0 {
        due = Some(money.format(status.balance_due));
    }
    render(OrderPage {
        layout: context.layout(&format!("Pedido {}", order.order_number)),
        token,
        number: order.order_number.clone(),
        title: order_title(status.step),
        date: order
            .order_date
            .as_deref()
            .and_then(|value| long_date(value, time_zone)),
        progress: order_progress(status.step),
        due,
        instructions,
        lines: order
            .items
            .iter()
            .map(|item| OrderLine {
                url: item
                    .product_handle
                    .as_deref()
                    .map(|handle| format!("/products/{handle}")),
                image: item.thumbnail.clone(),
                title: item.title.clone(),
                variant: variant_of(&item.title, item.variant_title.as_deref()),
                quantity: quantity_label(item.quantity),
                total: money.format(item.sub_total),
            })
            .collect(),
        ship_to: ship_to(order),
        subtotal: money.format(order.sub_total),
        shipping: price_or_free(&money, order.shipping),
        discount: discount(&money, order.discount),
        tax: tax(&money, order.tax),
        total: money.format(order.total),
    })
}

fn order_not_found(context: &Context) -> Result<Response, AppError> {
    render_status(
        StatusCode::NOT_FOUND,
        MessagePage {
            layout: context.layout("Pedido no encontrado"),
            heading: "No encontramos este pedido".to_string(),
            message: "Revisa el enlace del correo de tu pedido.".to_string(),
        },
    )
}

fn order_title(step: OrderStep) -> &'static str {
    match step {
        OrderStep::Pending | OrderStep::Other => "Pedido recibido",
        OrderStep::Confirmed => "Pedido confirmado",
        OrderStep::Shipped => "Pedido enviado",
        OrderStep::OutForDelivery => "En reparto",
        OrderStep::Delivered => "Pedido entregado",
        OrderStep::Cancelled => "Pedido cancelado",
    }
}

const PROGRESS: [(OrderStep, &str); 4] = [
    (OrderStep::Confirmed, "Confirmado"),
    (OrderStep::Shipped, "Enviado"),
    (OrderStep::OutForDelivery, "En reparto"),
    (OrderStep::Delivered, "Entregado"),
];

fn order_progress(step: OrderStep) -> Vec<ProgressStep> {
    if step == OrderStep::Cancelled {
        return Vec::new();
    }
    let reached = PROGRESS
        .iter()
        .position(|(candidate, _)| *candidate == step);
    PROGRESS
        .iter()
        .enumerate()
        .map(|(index, (_, label))| ProgressStep {
            label,
            done: reached.is_some_and(|reached| index <= reached),
            current: reached == Some(index),
        })
        .collect()
}

fn ship_to(order: &Order) -> Option<ShipTo> {
    let address = order.shipping_address.as_ref()?;
    let line = order
        .shipping_address_summary
        .clone()
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| address_line(address));
    Some(ShipTo {
        name: address.name.clone().unwrap_or_default(),
        address: line,
    })
}

fn payment_instructions(status: &OrderStatus, time_zone: &str) -> Option<Instructions> {
    if status.balance_due <= 0.0 {
        return None;
    }
    if let Some(pending) = &status.pending_payment {
        let method = pending.payment_method_code.as_deref().and_then(|code| {
            status
                .payment_methods
                .iter()
                .find(|method| method.code == code)
        });
        return Some(Instructions {
            method: method
                .map(|method| method.name.clone())
                .unwrap_or_else(|| "Pago pendiente".to_string()),
            description: method
                .and_then(|method| method.description.clone())
                .filter(|text| !text.is_empty()),
            accounts: Vec::new(),
            phone: None,
            holder: None,
            code: pending.voucher_code.clone(),
            qr: pending.qr_image_url.clone(),
            link: pending.action_url.clone(),
            expires: pending
                .expires_at
                .as_deref()
                .map(|value| long_date(value, time_zone).unwrap_or_else(|| value.to_string())),
        });
    }
    let code = status
        .order
        .payments
        .iter()
        .rev()
        .find(|payment| payment.payment_status == PaymentStatus::Pending)
        .and_then(|payment| payment.payment_code.as_deref())?;
    let method = status
        .payment_methods
        .iter()
        .find(|method| method.code == code)?;
    Some(Instructions {
        method: method.name.clone(),
        description: method.description.clone().filter(|text| !text.is_empty()),
        accounts: method.bank_accounts.iter().map(account_line).collect(),
        phone: method.phone_number.clone(),
        holder: method.account_holder.clone(),
        code: None,
        qr: method.qr_image_url.clone(),
        link: None,
        expires: None,
    })
}

fn account_line(account: &BankAccount) -> String {
    let kind = match account.account_type {
        BankAccountType::Savings => "Cuenta de ahorros",
        BankAccountType::Checking => "Cuenta corriente",
        BankAccountType::Other => "Cuenta",
    };
    let mut line = format!(
        "{} · {kind} {} · {}",
        account.bank_name, account.account_number, account.account_holder
    );
    if let Some(interbank) = &account.interbank_account_number {
        line.push_str(&format!(" · CCI {interbank}"));
    }
    line
}

const MONTHS: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];

fn long_date(value: &str, time_zone: &str) -> Option<String> {
    let timestamp = value.parse::<jiff::Timestamp>().ok()?;
    let zone = jiff::tz::TimeZone::get(time_zone).unwrap_or(jiff::tz::TimeZone::UTC);
    let date = timestamp.to_zoned(zone);
    let month = MONTHS.get(usize::try_from(date.month() - 1).ok()?)?;
    Some(format!(
        "{} de {month} de {}, {:02}:{:02}",
        date.day(),
        date.year(),
        date.hour(),
        date.minute()
    ))
}

pub async fn payment_return(Path(token): Path<String>) -> Response {
    let mut target = "/".to_string();
    if is_token(&token) {
        target = format!("/orders/{token}");
    }
    (
        [(header::CACHE_CONTROL, "private, no-store")],
        Redirect::to(&target),
    )
        .into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvincesQuery {
    department_code: String,
}

pub async fn provinces(
    State(state): State<AppState>,
    Query(query): Query<ProvincesQuery>,
) -> Result<Json<Vec<Area>>, AppError> {
    let store = state.store().await?;
    let areas = state
        .api
        .provinces(&store.country_code, &query.department_code)
        .await?;
    Ok(Json(areas))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DistrictsQuery {
    province_code: String,
}

pub async fn districts(
    State(state): State<AppState>,
    Query(query): Query<DistrictsQuery>,
) -> Result<Json<Vec<Area>>, AppError> {
    let store = state.store().await?;
    let areas = state
        .api
        .districts(&store.country_code, &query.province_code)
        .await?;
    Ok(Json(areas))
}

pub async fn missing(State(state): State<AppState>, jar: CookieJar) -> Result<Response, AppError> {
    let context = state.context(&jar).await?;
    not_found(&context)
}

fn not_found(context: &Context) -> Result<Response, AppError> {
    render_status(
        StatusCode::NOT_FOUND,
        MessagePage {
            layout: context.layout("Página no encontrada"),
            heading: "No encontramos esta página".to_string(),
            message: "Puede que el producto ya no esté publicado.".to_string(),
        },
    )
}

fn summary(money: &Money, cart: &Cart) -> Summary {
    let mut shipping = "Por calcular".to_string();
    if !cart.shipping_methods.is_empty() {
        shipping = price_or_free(money, cart.totals.shipping_total);
    }
    Summary {
        lines: cart
            .items
            .iter()
            .map(|item| SummaryLine {
                image: item.thumbnail.clone(),
                quantity: item.quantity,
                title: item.title.clone(),
                variant: variant_of(&item.title, item.variant_label.as_deref()),
                total: money.format(item.unit_price * f64::from(item.quantity)),
            })
            .collect(),
        subtotal: money.format(cart.totals.subtotal),
        shipping,
        shipping_promotions: shipping_promotions(money, cart),
        discount: discount(money, items_discount(&cart.totals)),
        tax: tax(money, cart.totals.tax_total),
        total: money.format(cart.totals.total),
        currency: cart.currency_code.clone(),
    }
}

fn variant_of(title: &str, label: Option<&str>) -> Option<String> {
    label
        .filter(|label| !label.is_empty() && *label != title)
        .map(str::to_string)
}

fn quantity_label(quantity: f64) -> String {
    if quantity.fract() == 0.0 {
        return format!("{quantity:.0}");
    }
    quantity.to_string()
}

fn price_or_free(money: &Money, amount: f64) -> String {
    if amount == 0.0 {
        return "Gratis".to_string();
    }
    money.format(amount)
}

fn rate_prices(
    money: &Money,
    price: f64,
    discounted_price: Option<f64>,
) -> (String, Option<String>) {
    match discounted_price {
        Some(discounted) if discounted < price => {
            (price_or_free(money, discounted), Some(money.format(price)))
        }
        _ => (price_or_free(money, price), None),
    }
}

fn items_discount(totals: &CartTotals) -> f64 {
    let discount = totals.discount_total - (totals.shipping_original_total - totals.shipping_total);
    (discount * 100.0).round() / 100.0
}

fn shipping_promotions(money: &Money, cart: &Cart) -> Vec<PromotionLine> {
    cart.promotions
        .iter()
        .filter(|promotion| promotion.target == PromotionTarget::Shipping && promotion.amount > 0.0)
        .map(|promotion| PromotionLine {
            name: promotion.name.clone(),
            amount: money.format(-promotion.amount),
        })
        .collect()
}

fn discount(money: &Money, amount: f64) -> Option<String> {
    if amount == 0.0 {
        return None;
    }
    Some(money.format(-amount.abs()))
}

fn tax(money: &Money, amount: f64) -> Option<String> {
    if amount <= 0.0 {
        return None;
    }
    Some(money.format(amount))
}

fn buyer_message(error: &ApiError) -> String {
    if error.status() == Some(429) {
        return "Hiciste muchos intentos seguidos. Espera unos segundos y vuelve a probar."
            .to_string();
    }
    let message = match error.code() {
        Some("Catalog.InsufficientStock") => {
            "No hay stock para esa cantidad. Prueba con menos unidades."
        }
        Some("Catalog.VariantNotFound") => "Esa variante ya no está a la venta.",
        Some("Carts.NotFound" | "Carts.NotActive") => {
            "Tu carrito ya no está disponible. Vuelve a agregar los productos."
        }
        Some("Checkout.InProgress") => "Ya estamos procesando tu pedido. Espera un momento.",
        Some("ShippingMethods.RateNotFound") => "Ese envío ya no está disponible. Elige otro.",
        Some("Payments.MethodNotAvailable") => {
            "Ese método de pago ya no está disponible. Elige otro."
        }
        Some("Payments.Rejected") => "La pasarela rechazó el pago. Prueba con otro método.",
        Some("Promotions.CodeNoLongerApplies" | "Promotions.NoLongerApplies") => {
            "Un descuento dejó de aplicar y cambió el total. Revísalo y confirma otra vez."
        }
        Some("Common.Validation") => return validation_message(error),
        Some(code) => {
            return format!("No pudimos completar este paso ({code}). Inténtalo de nuevo.");
        }
        None => "No pudimos completar este paso. Inténtalo de nuevo.",
    };
    message.to_string()
}

fn validation_message(error: &ApiError) -> String {
    let mut labels: Vec<&str> = Vec::new();
    for field in error.fields() {
        let name = field.rsplit('.').next().unwrap_or(field);
        let label = match name {
            "email" => "correo",
            "phone" => "teléfono",
            "firstName" | "name" => "nombre",
            "lastName" => "apellido",
            "address1" => "dirección",
            "department" | "departmentCode" | "province" | "provinceCode" | "city" | "district"
            | "districtCode" => "ubicación",
            _ => continue,
        };
        if !labels.contains(&label) {
            labels.push(label);
        }
    }
    if labels.is_empty() {
        return "Revisa los datos e inténtalo de nuevo.".to_string();
    }
    format!("Revisa estos datos: {}.", labels.join(", "))
}

fn cart_token(jar: &CookieJar) -> Option<String> {
    jar.get(CART_COOKIE)
        .map(|cookie| cookie.value().to_string())
        .filter(|token| is_token(token))
}

fn cart_cookie(token: String, secure: bool) -> Cookie<'static> {
    Cookie::build((CART_COOKIE, token))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(secure)
        .max_age(time::Duration::days(30))
        .build()
}

fn is_https(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .is_some_and(|value| value.as_bytes() == b"https")
}

fn is_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecomiq::{CartPromotion, CartShippingMethod, CartStatus};

    fn money() -> Money {
        Money::new("PEN", "PE")
    }

    fn promotion(name: &str, amount: f64, target: PromotionTarget) -> CartPromotion {
        CartPromotion {
            name: name.to_string(),
            amount,
            target,
        }
    }

    fn cart(promotions: Vec<CartPromotion>, discount_total: f64, total: f64) -> Cart {
        Cart {
            token: "cart".to_string(),
            status: CartStatus::InProgress,
            currency_code: "PEN".to_string(),
            email: None,
            phone: None,
            first_name: None,
            last_name: None,
            shipping_address: None,
            items: Vec::new(),
            shipping_methods: vec![CartShippingMethod {
                name: Some("Estándar".to_string()),
                seller_id: None,
                shipping_profile_id: None,
                shipping_method_id: "standard".to_string(),
                rate_id: None,
                target: "automatic".to_string(),
                target_id: None,
                service_code: None,
            }],
            promotions,
            totals: CartTotals {
                subtotal: 154.0,
                discount_total,
                shipping_original_total: 15.0,
                shipping_total: 0.0,
                tax_total: 0.0,
                total,
            },
        }
    }

    #[test]
    fn strikes_the_price_of_a_rate_lowered_by_a_promotion() {
        assert_eq!(
            rate_prices(&money(), 15.0, Some(0.0)),
            ("Gratis".to_string(), Some("S/\u{a0}15.00".to_string()))
        );
        assert_eq!(
            rate_prices(&money(), 15.0, Some(10.0)),
            (
                "S/\u{a0}10.00".to_string(),
                Some("S/\u{a0}15.00".to_string())
            )
        );
    }

    #[test]
    fn shows_the_price_of_a_rate_without_promotion() {
        assert_eq!(
            rate_prices(&money(), 15.0, None),
            ("S/\u{a0}15.00".to_string(), None)
        );
        assert_eq!(
            rate_prices(&money(), 0.0, Some(0.0)),
            ("Gratis".to_string(), None)
        );
    }

    #[test]
    fn shows_the_shipping_promotion_under_shipping_and_not_in_the_discounts() {
        let cart = cart(
            vec![
                promotion("Envío gratis", 15.0, PromotionTarget::Shipping),
                promotion("10% en relojes", 15.4, PromotionTarget::Items),
            ],
            30.4,
            138.6,
        );
        let summary = summary(&money(), &cart);
        assert_eq!(summary.discount.as_deref(), Some("-S/\u{a0}15.40"));
        assert_eq!(summary.shipping, "Gratis");
        let promotions: Vec<(&str, &str)> = summary
            .shipping_promotions
            .iter()
            .map(|line| (line.name.as_str(), line.amount.as_str()))
            .collect();
        assert_eq!(promotions, [("Envío gratis", "-S/\u{a0}15.00")]);
    }

    #[test]
    fn leaves_out_the_discounts_when_only_the_shipping_is_free() {
        let cart = cart(
            vec![promotion("Envío gratis", 15.0, PromotionTarget::Shipping)],
            15.0,
            154.0,
        );
        assert_eq!(summary(&money(), &cart).discount, None);
    }

    #[test]
    fn renders_the_struck_price_and_the_promotion_under_shipping() {
        let cart = cart(
            vec![promotion("Envío gratis", 15.0, PromotionTarget::Shipping)],
            15.0,
            154.0,
        );
        let (price, original) = rate_prices(&money(), 15.0, Some(0.0));
        let html = ShippingPage {
            layout: Layout {
                store_name: "Demo".to_string(),
                title: "Envío".to_string(),
                cart_count: 1,
                year: 2026,
            },
            summary: summary(&money(), &cart),
            contact: "ana@example.com".to_string(),
            address: "Av. Larco 123, Miraflores".to_string(),
            groups: vec![ShippingGroupChoice {
                legend: "Envío".to_string(),
                field: "rate_0".to_string(),
                rates: vec![RateChoice {
                    key: "standard".to_string(),
                    name: "Estándar".to_string(),
                    detail: None,
                    price,
                    original,
                    checked: true,
                }],
            }],
            error: None,
        }
        .render()
        .unwrap();
        assert!(html.contains("<span class=\"choice-price\"><s>S/\u{a0}15.00</s>Gratis</span>"));
        assert!(html.contains(
            "<dd class=\"totals-promotion\"><span>Envío gratis</span><span>-S/\u{a0}15.00</span></dd>"
        ));
    }
}
