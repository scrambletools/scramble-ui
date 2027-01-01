use iced_wgpu::core::{self, renderer::Headless, text::{self, Renderer as _}, Color, Font, Pixels, Point, Rectangle, Size, Renderer as _};
fn main(){
  let mut r=pollster::block_on(<iced_wgpu::Renderer as Headless>::new(Font::DEFAULT, Pixels(16.0), Some("wgpu"))).expect("no wgpu");
  let bounds=Rectangle::with_size(Size::new(400.0,120.0));
  r.reset(bounds);
  for (i,size) in [14.0f32,22.0,36.0].into_iter().enumerate(){
    let t=text::Text{content:"Hamburgefonstiv 日本 é".to_string(),bounds:Size::new(400.0,60.0),size:Pixels(size),line_height:text::LineHeight::default(),font:Font::DEFAULT,align_x:text::Alignment::Default,align_y:core::alignment::Vertical::Top,shaping:text::Shaping::Advanced,wrapping:text::Wrapping::None};
    r.fill_text(t,Point::new(5.0,5.0+34.0*i as f32),Color::from_rgba(0.1,0.3,0.6,0.5+0.25*i as f32),bounds);
  }
  let px=Headless::screenshot(&mut r,Size::new(400,120),1.0,Color::WHITE);
  let dark=px.chunks(4).filter(|p|p[0]<200).count();
  let sum=px.iter().fold(1469598103934665603u64,|h,b|(h^*b as u64).wrapping_mul(1099511628211));
  println!("{} dark {dark} sum {sum:016x}", r.name());
}
