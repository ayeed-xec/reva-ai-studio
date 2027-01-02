import { CardBooking } from './CardBooking';
import { CardHolds } from './CardHolds';
import { HolderDeskScreen } from './HolderDeskScreen';

export default function ResearchHomePage() {
  return (
    <>
      <HolderDeskScreen
        pool="researcher"
        title="Book a GPU"
        subtitle="Reserve a GPU share for an interactive session."
        showSlices
      />
      <div className="flex flex-col gap-8 empty:hidden">
        <CardHolds />
        <CardBooking />
      </div>
    </>
  );
}
