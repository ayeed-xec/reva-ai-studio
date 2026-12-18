import { CardBooking } from './CardBooking';
import { HolderDeskScreen } from './HolderDeskScreen';

export default function ResearchHomePage() {
  return (
    <>
      <HolderDeskScreen
        pool="researcher"
        title="Book a GPU"
        subtitle="See which GPU shares are free now and book one for an interactive session."
        showSlices
      />
      <CardBooking />
    </>
  );
}
